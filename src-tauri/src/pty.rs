//! Real terminals for the Orquestra canvas: one ConPTY per card, output kept in a bounded buffer.

use parking_lot::Mutex;
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const MAX_BUF: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum PtyEvent {
    Data(Vec<u8>),
    Exit(i32),
}

pub type Sink = Box<dyn Fn(PtyEvent) + Send + Sync>;
/// A viewer added with `tap`: its id, the recent output and the terminal size (cols, rows).
pub type Tap = (u64, Vec<u8>, (u16, u16));

const DSR: &[u8] = b"[6n";

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

struct Term {
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    buf: Mutex<VecDeque<u8>>,
    sink: Mutex<Arc<Sink>>,
    /// Extra viewers (the phone): they get the same events as the window, without replacing it.
    taps: Mutex<Vec<(u64, Arc<Sink>)>>,
    alive: AtomicBool,
    /// The buffer has dropped its oldest bytes at least once (its start may be mid-line).
    cut: AtomicBool,
    /// Exit code once the process ended (kept so a reopened window can show it).
    exit: Mutex<Option<i32>>,
    /// Kills the whole process tree (grandchildren too) when dropped.
    job: Mutex<Option<crate::job::Job>>,
    /// Current size (cols, rows): the screen is rebuilt at this size for `ler_saida`.
    size: Mutex<(u16, u16)>,
}

impl Term {
    fn emit(&self, e: PtyEvent) {
        let s = self.sink.lock().clone();
        let taps: Vec<Arc<Sink>> = self.taps.lock().iter().map(|(_, t)| t.clone()).collect();
        for t in taps {
            t(e.clone());
        }
        s(e);
    }
    fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
        self.writer.lock().take();
        self.master.lock().take();
    }
}

#[derive(Default)]
pub struct Ptys {
    map: Arc<Mutex<HashMap<String, Arc<Term>>>>,
}

/// Where a buffer can be shown from: if it was cut, start after the first newline (not mid UTF-8 / ESC).
pub fn safe_start(buf: &[u8], cut: bool) -> &[u8] {
    if !cut {
        return buf;
    }
    match buf.iter().take(4096).position(|&b| b == b'\n') {
        Some(i) => &buf[i + 1..],
        None => buf,
    }
}

impl Ptys {
    fn get(&self, id: &str) -> Result<Arc<Term>, String> {
        self.map.lock().get(id).cloned().ok_or_else(|| format!("terminal {id} não existe"))
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(&self, id: &str, program: &str, args: &[String], cwd: &Path, cols: u16, rows: u16, sink: Sink) -> Result<(), String> {
        self.spawn_env(id, program, args, &[], cwd, cols, rows, sink)
    }

    /// Like `spawn`, with extra environment variables for the process (and everything started inside it).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_env(
        &self, id: &str, program: &str, args: &[String], env: &[(String, String)], cwd: &Path, cols: u16, rows: u16, sink: Sink,
    ) -> Result<(), String> {
        self.kill(id);
        let pair = native_pty_system()
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| format!("não consegui abrir o terminal: {e}"))?;
        let mut cmd = CommandBuilder::new(program);
        cmd.args(args);
        cmd.cwd(cwd);
        // a Claude started from the canvas is a top-level session, even if the Ilha itself was opened from one
        for (k, _) in std::env::vars_os() {
            let k = k.to_string_lossy();
            if matches!(k.as_ref(), "CLAUDECODE" | "CLAUDE_CODE_ENTRYPOINT" | "CLAUDE_CODE_SSE_PORT" | "CLAUDE_CODE_CHILD_SESSION") {
                cmd.env_remove(k.as_ref());
            }
        }
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut child = pair.slave.spawn_command(cmd).map_err(|e| format!("não consegui iniciar \"{program}\": {e}"))?;
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pair.master.take_writer().map_err(|e| e.to_string())?;
        let term = Arc::new(Term {
            writer: Mutex::new(Some(writer)),
            master: Mutex::new(Some(pair.master)),
            killer: Mutex::new(child.clone_killer()),
            buf: Mutex::new(VecDeque::new()),
            sink: Mutex::new(Arc::new(sink)),
            taps: Mutex::new(Vec::new()),
            alive: AtomicBool::new(true),
            cut: AtomicBool::new(false),
            exit: Mutex::new(None),
            job: Mutex::new(crate::job::Job::new().filter(|j| child.process_id().is_some_and(|pid| j.add_pid(pid)))),
            size: Mutex::new((cols, rows)),
        });
        self.map.lock().insert(id.to_string(), term.clone());

        let t = term.clone();
        thread::Builder::new()
            .name(format!("pty-read-{id}"))
            .spawn(move || {
                let mut reader = reader;
                let mut chunk = [0u8; 8192];
                // ConPTY asks for the cursor position once at startup and blocks until answered.
                let mut first_dsr = true;
                loop {
                    match reader.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let mut data = chunk[..n].to_vec();
                            if first_dsr {
                                if let Some(i) = find(&data, DSR) {
                                    first_dsr = false;
                                    data.drain(i..i + DSR.len());
                                    if let Some(w) = t.writer.lock().as_mut() {
                                        let _ = w.write_all(b"[1;1R").and_then(|_| w.flush());
                                    }
                                }
                            }
                            if data.is_empty() {
                                continue;
                            }
                            // append + emit under the buffer lock: an attach (which also takes it) gets either
                            // this chunk in its snapshot or as a live event, never both nor neither
                            let mut b = t.buf.lock();
                            b.extend(&data);
                            let over = b.len().saturating_sub(MAX_BUF);
                            if over > 0 {
                                b.drain(..over);
                                t.cut.store(true, Ordering::SeqCst);
                            }
                            t.emit(PtyEvent::Data(data));
                            drop(b);
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;

        let t = term;
        let map = self.map.clone();
        let key = id.to_string();
        thread::Builder::new()
            .name(format!("pty-wait-{id}"))
            .spawn(move || {
                let code = child.wait().map(|s| s.exit_code() as i32).unwrap_or(-1);
                // ConPTY delivers the last bytes slightly after the process exits
                thread::sleep(Duration::from_millis(250));
                *t.exit.lock() = Some(code);
                t.close();
                // only the terminal that is still this card's current one may report its end
                // (a replaced one — double click on "Iniciar" — must not mark the new one as ended)
                let current = map.lock().get(&key).is_some_and(|x| Arc::ptr_eq(x, &t));
                if current {
                    t.emit(PtyEvent::Exit(code));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn write(&self, id: &str, data: &[u8]) -> Result<(), String> {
        let t = self.get(id)?;
        let mut w = t.writer.lock();
        let w = w.as_mut().ok_or("o terminal já foi encerrado")?;
        w.write_all(data).and_then(|_| w.flush()).map_err(|e| e.to_string())
    }

    pub fn resize(&self, id: &str, cols: u16, rows: u16) -> Result<(), String> {
        let t = self.get(id)?;
        let m = t.master.lock();
        let m = m.as_ref().ok_or("o terminal já foi encerrado")?;
        m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| e.to_string())?;
        *t.size.lock() = (cols, rows);
        Ok(())
    }

    pub fn kill(&self, id: &str) {
        let t = self.map.lock().remove(id);
        if let Some(t) = t {
            let _ = t.killer.lock().kill();
            t.close();
            t.job.lock().take(); // closing the job ends every process the terminal started
        }
    }

    /// Replaces the output sink (window reopened) and returns the recent output (from a safe point).
    pub fn attach(&self, id: &str, sink: Sink) -> Result<Vec<u8>, String> {
        let t = self.get(id)?;
        let buf = t.buf.lock();
        *t.sink.lock() = Arc::new(sink);
        let all: Vec<u8> = buf.iter().copied().collect();
        Ok(safe_start(&all, t.cut.load(Ordering::SeqCst)).to_vec())
    }

    /// Adds a viewer next to the window's sink. Returns its id, the recent output (from a safe point)
    /// and the terminal size. Same locking as `attach`: no chunk is lost or doubled.
    pub fn tap(&self, id: &str, sink: Sink) -> Result<Tap, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let t = self.get(id)?;
        let buf = t.buf.lock();
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        t.taps.lock().push((n, Arc::new(sink)));
        let all: Vec<u8> = buf.iter().copied().collect();
        let size = *t.size.lock();
        Ok((n, safe_start(&all, t.cut.load(Ordering::SeqCst)).to_vec(), size))
    }

    pub fn untap(&self, id: &str, tap: u64) {
        if let Ok(t) = self.get(id) {
            t.taps.lock().retain(|(n, _)| *n != tap);
        }
    }

    pub fn size(&self, id: &str) -> Option<(u16, u16)> {
        self.map.lock().get(id).map(|t| *t.size.lock())
    }

    /// Exit code when the process has ended (None while running or unknown).
    pub fn exit_code(&self, id: &str) -> Option<i32> {
        self.map.lock().get(id).and_then(|t| *t.exit.lock())
    }

    pub fn alive(&self, id: &str) -> bool {
        self.map.lock().get(id).is_some_and(|t| t.alive.load(Ordering::SeqCst))
    }

    /// The terminal as a person sees it (scrollback + screen), rebuilt from the recent output:
    /// spinners and redraws collapse into their final state. For agents reading each other.
    pub fn screen(&self, id: &str) -> Vec<String> {
        let Ok(t) = self.get(id) else { return vec![] };
        let (cols, rows) = *t.size.lock();
        let all: Vec<u8> = t.buf.lock().iter().copied().collect();
        render_screen(safe_start(&all, t.cut.load(Ordering::SeqCst)), cols, rows)
    }

    /// Last `max` bytes of output as text (agents reading each other: `ler_saida`).
    pub fn tail(&self, id: &str, max: usize) -> String {
        let Ok(t) = self.get(id) else { return String::new() };
        let b = t.buf.lock();
        let start = b.len().saturating_sub(max);
        let bytes: Vec<u8> = b.iter().skip(start).copied().collect();
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

/// Rebuilds terminal output into the lines a person would see: scrollback first, then the screen.
/// Trailing spaces trimmed, runs of blank lines collapsed, trailing blank lines dropped.
pub fn render_screen(bytes: &[u8], cols: u16, rows: u16) -> Vec<String> {
    let (cols, rows) = (cols.max(20), rows.max(5));
    let mut p = vt100::Parser::new(rows, cols, 4000);
    p.process(bytes);
    p.screen_mut().set_scrollback(usize::MAX);
    let mut off = p.screen().scrollback();
    let mut raw: Vec<String> = Vec::new();
    // page through the scrollback (oldest first): at offset `off` the view starts `off` lines above the screen
    while off > 0 {
        p.screen_mut().set_scrollback(off);
        let take = off.min(rows as usize);
        raw.extend(p.screen().rows(0, cols).take(take));
        off -= take;
    }
    p.screen_mut().set_scrollback(0);
    raw.extend(p.screen().rows(0, cols));
    let mut out: Vec<String> = Vec::new();
    for l in raw {
        let l = l.trim_end().to_string();
        if l.is_empty() && out.last().is_some_and(|x: &String| x.is_empty()) {
            continue;
        }
        out.push(l);
    }
    while out.last().is_some_and(|x| x.is_empty()) {
        out.pop();
    }
    while out.first().is_some_and(|x| x.is_empty()) {
        out.remove(0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn sink() -> (Sink, mpsc::Receiver<PtyEvent>) {
        let (tx, rx) = mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        (Box::new(move |e| { let _ = tx.lock().unwrap().send(e); }), rx)
    }

    fn wait_for(rx: &mpsc::Receiver<PtyEvent>, secs: u64, mut done: impl FnMut(&[u8], Option<i32>) -> bool) -> (Vec<u8>, Option<i32>) {
        let end = Instant::now() + Duration::from_secs(secs);
        let mut out = Vec::new();
        let mut code = None;
        while Instant::now() < end {
            if let Ok(e) = rx.recv_timeout(Duration::from_millis(100)) {
                match e {
                    PtyEvent::Data(d) => out.extend(d),
                    PtyEvent::Exit(c) => code = Some(c),
                }
            }
            if done(&out, code) {
                break;
            }
        }
        (out, code)
    }

    fn cwd() -> std::path::PathBuf {
        std::env::temp_dir()
    }

    #[test]
    fn spawn_eco() {
        let p = Ptys::default();
        let (s, rx) = sink();
        p.spawn("a", "cmd.exe", &["/c".into(), "echo oi-ilha".into()], &cwd(), 80, 24, s).unwrap();
        let (out, code) = wait_for(&rx, 10, |_, c| c.is_some());
        assert!(String::from_utf8_lossy(&out).contains("oi-ilha"), "saída: {}", String::from_utf8_lossy(&out));
        assert_eq!(code, Some(0));
    }

    #[test]
    fn env_chega_no_terminal() {
        let p = Ptys::default();
        let (s, rx) = sink();
        let env = [("ILHA_TESTE_ENV".to_string(), "cracha-ok".to_string())];
        p.spawn_env("g", "cmd.exe", &["/c".into(), "echo %ILHA_TESTE_ENV%".into()], &env, &cwd(), 80, 24, s).unwrap();
        let (out, _) = wait_for(&rx, 10, |_, c| c.is_some());
        assert!(String::from_utf8_lossy(&out).contains("cracha-ok"), "saída: {}", String::from_utf8_lossy(&out));
    }

    #[test]
    fn write_chega() {
        let p = Ptys::default();
        let (s, rx) = sink();
        p.spawn("b", "cmd.exe", &[], &cwd(), 80, 24, s).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        p.write("b", b"echo xyz-123\r\n").unwrap();
        let (out, _) = wait_for(&rx, 10, |o, _| String::from_utf8_lossy(o).matches("xyz-123").count() >= 2);
        assert!(String::from_utf8_lossy(&out).matches("xyz-123").count() >= 2);
        p.kill("b");
    }

    #[test]
    fn spawn_comando_inexistente() {
        let p = Ptys::default();
        let (s, _rx) = sink();
        let e = p.spawn("c", "programa-que-nao-existe-ilha.exe", &[], &cwd(), 80, 24, s).unwrap_err();
        assert!(e.contains("programa-que-nao-existe-ilha"), "erro: {e}");
        assert!(!p.alive("c"));
    }

    #[test]
    fn processo_sai_sozinho() {
        let p = Ptys::default();
        let (s, rx) = sink();
        p.spawn("d", "cmd.exe", &["/c".into(), "exit 3".into()], &cwd(), 80, 24, s).unwrap();
        let (_, code) = wait_for(&rx, 10, |_, c| c.is_some());
        assert_eq!(code, Some(3));
        std::thread::sleep(Duration::from_millis(200));
        assert!(!p.alive("d"));
    }

    #[test]
    fn reconecta_buffer() {
        let p = Ptys::default();
        let (s, rx) = sink();
        p.spawn("e", "cmd.exe", &[], &cwd(), 80, 24, s).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        p.write("e", b"echo antes-777\r\n").unwrap();
        wait_for(&rx, 10, |o, _| String::from_utf8_lossy(o).matches("antes-777").count() >= 2);
        let (s2, rx2) = sink();
        let buf = p.attach("e", s2).unwrap();
        assert!(String::from_utf8_lossy(&buf).contains("antes-777"));
        p.write("e", b"echo depois-888\r\n").unwrap();
        let (out, _) = wait_for(&rx2, 10, |o, _| String::from_utf8_lossy(o).contains("depois-888"));
        assert!(String::from_utf8_lossy(&out).contains("depois-888"));
        assert!(p.tail("e", 4096).contains("depois-888"));
        p.kill("e");
    }

    #[test]
    fn espiao_recebe_junto_com_a_janela() {
        let p = Ptys::default();
        let (s, rx) = sink();
        p.spawn("t", "cmd.exe", &[], &cwd(), 80, 24, s).unwrap();
        std::thread::sleep(Duration::from_millis(800));
        p.write("t", b"echo antes-321\r\n").unwrap();
        wait_for(&rx, 10, |o, _| String::from_utf8_lossy(o).matches("antes-321").count() >= 2);
        let (s2, rx2) = sink();
        let (n, buf, size) = p.tap("t", s2).unwrap();
        assert!(String::from_utf8_lossy(&buf).contains("antes-321"));
        assert_eq!(size, (80, 24));
        p.write("t", b"echo depois-654\r\n").unwrap();
        let (janela, _) = wait_for(&rx, 10, |o, _| String::from_utf8_lossy(o).contains("depois-654"));
        let (celular, _) = wait_for(&rx2, 10, |o, _| String::from_utf8_lossy(o).contains("depois-654"));
        assert!(String::from_utf8_lossy(&janela).contains("depois-654"));
        assert!(String::from_utf8_lossy(&celular).contains("depois-654"));
        p.untap("t", n);
        p.kill("t");
    }

    #[test]
    fn exit_do_processo_antigo_nao_vaza() {
        let p = Ptys::default();
        let (s1, rx1) = sink();
        p.spawn("g", "cmd.exe", &["/c".into(), "ping -n 4 127.0.0.1 >nul".into()], &cwd(), 80, 24, s1).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let (s2, _rx2) = sink();
        // second start (double click on "Iniciar"): the first process is killed, its Exit must not reach anyone
        p.spawn("g", "cmd.exe", &[], &cwd(), 80, 24, s2).unwrap();
        let (_, code) = wait_for(&rx1, 3, |_, c| c.is_some());
        assert_eq!(code, None, "o Exit do processo velho chegou no canal velho");
        assert!(p.alive("g"), "o terminal novo continua vivo");
        p.kill("g");
    }

    #[test]
    fn quem_saiu_guarda_codigo_e_saida() {
        let p = Ptys::default();
        let (s, rx) = sink();
        p.spawn("h", "cmd.exe", &["/c".into(), "echo final-999 & exit 5".into()], &cwd(), 80, 24, s).unwrap();
        wait_for(&rx, 10, |_, c| c.is_some());
        assert!(!p.alive("h"));
        assert_eq!(p.exit_code("h"), Some(5));
        let (s2, _r2) = sink();
        let buf = p.attach("h", s2).unwrap();
        assert!(String::from_utf8_lossy(&buf).contains("final-999"));
    }

    #[test]
    fn fechar_mata_os_netos() {
        let p = Ptys::default();
        let (s, _rx) = sink();
        // the terminal starts a background "grandchild" (like a dev server started by Claude)
        p.spawn("n", "cmd.exe", &["/k".into(), "start /b ping -n 61 127.0.0.9 >nul".into()], &cwd(), 80, 24, s).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let count = || {
            let o = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", "@(Get-CimInstance Win32_Process -Filter \"Name='PING.EXE'\" | Where-Object { $_.CommandLine -like '*127.0.0.9*' }).Count"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().unwrap_or(0)
        };
        assert!(count() >= 1, "o neto devia estar rodando");
        p.kill("n");
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(count(), 0, "o neto sobreviveu ao fechar o cartão");
    }

    #[test]
    fn tela_montada_como_no_terminal() {
        // a spinner redrawn in place shows only its last state
        assert_eq!(render_screen(b"Working.\rWorking..\rWorking...\r\nfeito\r\n", 40, 10), ["Working...", "feito"]);
        // cursor-forward is spacing, not glue ("Voumediras3areas")
        assert_eq!(render_screen(b"Vou\x1b[1Cmedir\x1b[1Cas\x1b[1C3", 40, 10), ["Vou medir as 3"]);
        // a line erased and rewritten
        assert_eq!(render_screen(b"abc\r\nvelho\x1b[2K\x1b[1Gnovo", 40, 10), ["abc", "novo"]);
        // what scrolled off the screen is still there (scrollback), oldest first
        let mut many = Vec::new();
        for i in 0..30 {
            many.extend(format!("linha {i}\r\n").bytes());
        }
        let r = render_screen(&many, 40, 10);
        assert_eq!(r.first().map(String::as_str), Some("linha 0"));
        assert_eq!(r.last().map(String::as_str), Some("linha 29"));
        assert_eq!(r.len(), 30);
        // runs of blank lines collapse to one
        assert_eq!(render_screen(b"a\r\n\r\n\r\n\r\nb", 40, 10), ["a", "", "b"]);
    }

    #[test]
    fn inicio_seguro_do_buffer() {
        // a cut buffer starts mid-line / mid-UTF-8 / mid-ESC: begin after the first newline
        assert_eq!(safe_start(b"\x9d\xa3[31mresto\nlinha boa\n", true), b"linha boa\n");
        assert_eq!(safe_start(b"tudo inteiro\n", false), b"tudo inteiro\n");
        // no newline in the first 4 KB: keep it (better than nothing)
        assert_eq!(safe_start(b"sem quebra", true), b"sem quebra");
    }

    #[test]
    fn buffer_limitado() {
        let p = Ptys::default();
        let (s, rx) = sink();
        let script = "for /L %i in (1,1,6000) do @echo linha-de-teste-com-algum-tamanho-%i";
        p.spawn("f", "cmd.exe", &["/c".into(), script.into()], &cwd(), 120, 30, s).unwrap();
        wait_for(&rx, 60, |_, c| c.is_some());
        let (s2, _rx2) = sink();
        let buf = p.attach("f", s2).unwrap_or_default();
        assert!(buf.len() <= MAX_BUF, "buffer {}", buf.len());
        assert!(buf.len() > MAX_BUF / 2, "buffer pequeno demais: {}", buf.len());
    }
}
