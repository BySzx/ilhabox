//! Portais: a headless Edge per canvas card, driven over the Chrome DevTools Protocol (CDP).
//! The page is streamed into the card (screencast) and the user's clicks/keys go back to it.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Device {
    pub key: &'static str,
    pub nome: &'static str,
    pub w: u32,
    pub h: u32,
    pub dpr: f64,
    pub mobile: bool,
    pub ua: &'static str,
}

pub const DEVICES: [Device; 3] = [
    Device { key: "desktop", nome: "Computador", w: 1280, h: 800, dpr: 1.0, mobile: false, ua: "" },
    Device {
        key: "iphone",
        nome: "iPhone 15",
        w: 393,
        h: 852,
        dpr: 3.0,
        mobile: true,
        ua: "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1",
    },
    Device {
        key: "galaxy",
        nome: "Galaxy S24",
        w: 360,
        h: 780,
        dpr: 3.0,
        mobile: true,
        ua: "Mozilla/5.0 (Linux; Android 14; SM-S921B) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Mobile Safari/537.36",
    },
];

/// Device preset by key (anything unknown = desktop).
pub fn device(key: &str) -> Device {
    DEVICES.iter().copied().find(|d| d.key == key).unwrap_or(DEVICES[0])
}

/// Card pixel (inside the shown image of size `shown_w`×`shown_h`) → page CSS pixel of a `dev`-sized viewport.
pub fn to_page(x: f64, y: f64, shown_w: f64, shown_h: f64, dev: &Device) -> (f64, f64) {
    let sx = if shown_w > 0.0 { dev.w as f64 / shown_w } else { 1.0 };
    let sy = if shown_h > 0.0 { dev.h as f64 / shown_h } else { 1.0 };
    ((x * sx).clamp(0.0, dev.w as f64), (y * sy).clamp(0.0, dev.h as f64))
}

/// Port from Edge's `DevToolsActivePort` file (first line).
pub fn parse_active_port(text: &str) -> Option<u16> {
    text.lines().next()?.trim().parse().ok()
}

/// `webSocketDebuggerUrl` of the first "page" target in `/json/list`.
pub fn page_ws(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    v.as_array()?.iter().find(|t| t["type"] == "page")?["webSocketDebuggerUrl"].as_str().map(str::to_string)
}

// ---------------------------------------------------------------- engine

use parking_lot::Mutex;
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type FrameSink = Box<dyn Fn(String) + Send + Sync>;

fn edge_exe() -> Option<PathBuf> {
    let mut c = vec![];
    for var in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            c.push(PathBuf::from(base).join("Microsoft").join("Edge").join("Application").join("msedge.exe"));
        }
    }
    c.into_iter().find(|p| p.is_file())
}

type Pending = HashMap<u64, mpsc::Sender<Result<Value, String>>>;

/// One running portal: Edge process + a CDP connection owned by an I/O thread.
pub struct Portal {
    child: Mutex<Option<Child>>,
    _job: Option<crate::job::Job>,
    profile: PathBuf,
    out: mpsc::Sender<String>,
    pending: Arc<Mutex<Pending>>,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    sink: Arc<Mutex<Option<FrameSink>>>,
    console: Arc<Mutex<VecDeque<String>>>,
    pub device: Mutex<Device>,
    last_frame: Arc<Mutex<Option<String>>>,
}

pub(crate) fn http_get(port: u16, path: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
    // Edge keeps the connection open: read until the body announced by Content-Length is complete
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
        let text = String::from_utf8_lossy(&buf);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let len = head
                .lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)));
            if len.is_some_and(|n| body.len() >= n) {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&buf).into_owned();
    text.split_once("\r\n\r\n").map(|(_, b)| b.to_string())
}

impl Portal {
    /// Starts a headless Edge with its own throwaway profile and connects to its page target.
    pub fn start(id: &str) -> Result<Arc<Portal>, String> {
        let exe = edge_exe().ok_or("não achei o Microsoft Edge neste PC")?;
        let safe: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        let profile = std::env::temp_dir().join(format!("ilha-portal-{safe}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
        let mut cmd = Command::new(exe);
        cmd.args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-features=msEdgeSidebarV2,EdgeCollections",
            "--window-size=1280,800",
            "about:blank",
        ])
        .arg(format!("--user-data-dir={}", profile.display()));
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let child = cmd.spawn().map_err(|e| format!("não consegui abrir o Edge: {e}"))?;
        let job = crate::job::Job::new().filter(|j| j.add_child(&child));
        // the browser writes its port here once it's ready
        let deadline = Instant::now() + Duration::from_secs(15);
        let port = loop {
            if let Some(p) = std::fs::read_to_string(profile.join("DevToolsActivePort")).ok().as_deref().and_then(parse_active_port) {
                break p;
            }
            if Instant::now() > deadline {
                return Err("o Edge não respondeu a tempo".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        let ws_url = (0..50)
            .find_map(|_| {
                let r = http_get(port, "/json/list").and_then(|b| page_ws(&b));
                if r.is_none() {
                    std::thread::sleep(Duration::from_millis(100));
                }
                r
            })
            .ok_or("não achei a página do Edge")?;
        let (mut ws, _) = tungstenite::connect(ws_url.as_str()).map_err(|e| format!("CDP: {e}"))?;
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(15)));
        }
        let (out, out_rx) = mpsc::channel::<String>();
        let p = Arc::new(Portal {
            child: Mutex::new(Some(child)),
            _job: job,
            profile,
            out,
            pending: Arc::new(Mutex::new(HashMap::new())),
            next: AtomicU64::new(1),
            alive: Arc::new(AtomicBool::new(true)),
            sink: Arc::new(Mutex::new(None)),
            console: Arc::new(Mutex::new(VecDeque::new())),
            device: Mutex::new(DEVICES[0]),
            last_frame: Arc::new(Mutex::new(None)),
        });
        let (pending, alive, sink, console, last) = (p.pending.clone(), p.alive.clone(), p.sink.clone(), p.console.clone(), p.last_frame.clone());
        std::thread::Builder::new()
            .name(format!("portal-{safe}"))
            .spawn(move || {
                // ack held back: Edge sends the next frame only after it, so this caps the frame rate
                let mut ack: Option<(u64, std::time::Instant)> = None;
                while alive.load(Ordering::SeqCst) {
                    if let Some((sid, at)) = ack {
                        if at.elapsed() >= FRAME_GAP {
                            ack = None;
                            let m = serde_json::json!({ "id": 0, "method": "Page.screencastFrameAck", "params": { "sessionId": sid } }).to_string();
                            if ws.send(tungstenite::Message::Text(m)).is_err() {
                                alive.store(false, Ordering::SeqCst);
                            }
                        }
                    }
                    while let Ok(m) = out_rx.try_recv() {
                        if ws.send(tungstenite::Message::Text(m)).is_err() {
                            alive.store(false, Ordering::SeqCst);
                        }
                    }
                    match ws.read() {
                        Ok(tungstenite::Message::Text(t)) => {
                            let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                            if let Some(id) = v["id"].as_u64() {
                                if let Some(tx) = pending.lock().remove(&id) {
                                    let r = if v["error"].is_object() { Err(v["error"]["message"].as_str().unwrap_or("erro").to_string()) } else { Ok(v["result"].clone()) };
                                    let _ = tx.send(r);
                                }
                                continue;
                            }
                            match v["method"].as_str().unwrap_or_default() {
                                "Page.screencastFrame" => {
                                    let sid = v["params"]["sessionId"].as_u64().unwrap_or(0);
                                    ack = Some((sid, std::time::Instant::now()));
                                    if let Some(data) = v["params"]["data"].as_str() {
                                        *last.lock() = Some(data.to_string());
                                        if let Some(s) = sink.lock().as_ref() {
                                            s(data.to_string());
                                        }
                                    }
                                }
                                "Runtime.consoleAPICalled" => {
                                    let kind = v["params"]["type"].as_str().unwrap_or("log");
                                    if kind == "error" || kind == "warning" {
                                        let msg: Vec<String> = v["params"]["args"].as_array().map(|a| a.iter().map(|x| x["value"].as_str().map(str::to_string).unwrap_or_else(|| x["description"].as_str().unwrap_or("").to_string())).collect()).unwrap_or_default();
                                        push_console(&console, format!("[{kind}] {}", msg.join(" ")));
                                    }
                                }
                                "Runtime.exceptionThrown" => {
                                    let d = &v["params"]["exceptionDetails"];
                                    push_console(&console, format!("[erro] {}", d["exception"]["description"].as_str().or(d["text"].as_str()).unwrap_or("exceção")));
                                }
                                "Log.entryAdded" => {
                                    let e = &v["params"]["entry"];
                                    if e["level"] == "error" || e["level"] == "warning" {
                                        push_console(&console, format!("[{}] {}", e["level"].as_str().unwrap_or(""), e["text"].as_str().unwrap_or("")));
                                    }
                                }
                                _ => {}
                            }
                        }
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                        Err(_) => alive.store(false, Ordering::SeqCst),
                    }
                }
                for (_, tx) in pending.lock().drain() {
                    let _ = tx.send(Err("o portal foi fechado".into()));
                }
            })
            .map_err(|e| e.to_string())?;
        for m in ["Page.enable", "Runtime.enable", "Log.enable"] {
            let _ = p.call(m, serde_json::json!({}));
        }
        Ok(p)
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// One CDP command, waits for its answer.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        if !self.alive() {
            return Err("o portal está fechado".into());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        self.pending.lock().insert(id, tx);
        self.out.send(serde_json::json!({ "id": id, "method": method, "params": params }).to_string()).map_err(|_| "o portal está fechado".to_string())?;
        rx.recv_timeout(Duration::from_secs(20)).map_err(|_| format!("o navegador não respondeu ({method})"))?
    }

    pub fn eval(&self, expr: &str) -> Result<Value, String> {
        let r = self.call("Runtime.evaluate", serde_json::json!({ "expression": expr, "returnByValue": true, "awaitPromise": true }))?;
        if let Some(e) = r["exceptionDetails"].as_object() {
            return Err(e.get("text").and_then(|t| t.as_str()).unwrap_or("erro no script").to_string());
        }
        Ok(r["result"]["value"].clone())
    }

    pub fn navigate(&self, url: &str) -> Result<(), String> {
        let url = normalize_url(url);
        let r = self.call("Page.navigate", serde_json::json!({ "url": url }))?;
        if let Some(e) = r["errorText"].as_str() {
            return Err(format!("não abriu {url}: {e}"));
        }
        // wait for the load (bounded)
        let end = Instant::now() + Duration::from_secs(15);
        while Instant::now() < end {
            if self.eval("document.readyState").ok().and_then(|v| v.as_str().map(str::to_string)).as_deref() == Some("complete") {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        Ok(())
    }

    pub fn set_device(&self, key: &str) -> Result<Device, String> {
        let d = device(key);
        self.call(
            "Emulation.setDeviceMetricsOverride",
            serde_json::json!({ "width": d.w, "height": d.h, "deviceScaleFactor": if d.mobile { d.dpr } else { 1.0 }, "mobile": d.mobile }),
        )?;
        self.call("Emulation.setTouchEmulationEnabled", serde_json::json!({ "enabled": d.mobile, "maxTouchPoints": if d.mobile { 5 } else { 1 } }))?;
        let ua = if d.ua.is_empty() { self.eval("navigator.userAgent")?.as_str().unwrap_or_default().replace("HeadlessEdg", "Edg") } else { d.ua.to_string() };
        self.call("Emulation.setUserAgentOverride", serde_json::json!({ "userAgent": ua }))?;
        *self.device.lock() = d;
        Ok(d)
    }

    pub fn start_screencast(&self, sink: FrameSink) -> Result<(), String> {
        if let Some(last) = self.last_frame.lock().clone() {
            sink(last); // show something right away
        }
        *self.sink.lock() = Some(sink);
        let d = *self.device.lock();
        self.call(
            "Page.startScreencast",
            serde_json::json!({ "format": "jpeg", "quality": 60, "maxWidth": d.w.min(1280), "maxHeight": d.h.min(1000), "everyNthFrame": 1 }),
        )
        .map(|_| ())
    }

    pub fn stop_screencast(&self) {
        *self.sink.lock() = None;
        let _ = self.call("Page.stopScreencast", serde_json::json!({}));
    }

    /// Click at page CSS coordinates (touch on mobile devices).
    pub fn click_at(&self, x: f64, y: f64) -> Result<(), String> {
        let d = *self.device.lock();
        if d.mobile {
            for t in ["touchStart", "touchEnd"] {
                let pts = if t == "touchEnd" { serde_json::json!([]) } else { serde_json::json!([{ "x": x, "y": y }]) };
                self.call("Input.dispatchTouchEvent", serde_json::json!({ "type": t, "touchPoints": pts }))?;
            }
            return Ok(());
        }
        for t in ["mouseMoved", "mousePressed", "mouseReleased"] {
            self.call("Input.dispatchMouseEvent", serde_json::json!({ "type": t, "x": x, "y": y, "button": "left", "buttons": if t == "mousePressed" { 1 } else { 0 }, "clickCount": 1 }))?;
        }
        Ok(())
    }

    /// Click on the center of the first element matching `selector`.
    pub fn click_selector(&self, selector: &str) -> Result<(f64, f64), String> {
        let sel = serde_json::to_string(selector).unwrap_or_default();
        let r = self.eval(&format!(
            "(()=>{{const e=document.querySelector({sel}); if(!e) return null; e.scrollIntoView({{block:'center'}}); const r=e.getBoundingClientRect(); return [r.x+r.width/2, r.y+r.height/2];}})()"
        ))?;
        let (Some(x), Some(y)) = (r[0].as_f64(), r[1].as_f64()) else { return Err(format!("não achei nada com o seletor {selector}")) };
        self.click_at(x, y)?;
        Ok((x, y))
    }

    pub fn type_text(&self, text: &str, enter: bool) -> Result<(), String> {
        self.call("Input.insertText", serde_json::json!({ "text": text }))?;
        if enter {
            self.key("Enter")?;
        }
        Ok(())
    }

    pub fn key(&self, key: &str) -> Result<(), String> {
        let (code, vk, text) = match key {
            "Enter" => ("Enter", 13, "\r"),
            "Backspace" => ("Backspace", 8, ""),
            "Tab" => ("Tab", 9, ""),
            "Escape" => ("Escape", 27, ""),
            "ArrowUp" => ("ArrowUp", 38, ""),
            "ArrowDown" => ("ArrowDown", 40, ""),
            "ArrowLeft" => ("ArrowLeft", 37, ""),
            "ArrowRight" => ("ArrowRight", 39, ""),
            "Delete" => ("Delete", 46, ""),
            _ => return self.type_text(key, false),
        };
        self.call("Input.dispatchKeyEvent", serde_json::json!({ "type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "key": key, "code": code, "windowsVirtualKeyCode": vk, "text": text }))?;
        self.call("Input.dispatchKeyEvent", serde_json::json!({ "type": "keyUp", "key": key, "code": code, "windowsVirtualKeyCode": vk }))?;
        Ok(())
    }

    pub fn scroll(&self, x: f64, y: f64, dy: f64) -> Result<(), String> {
        self.call("Input.dispatchMouseEvent", serde_json::json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": 0, "deltaY": dy })).map(|_| ())
    }

    /// Screenshot (JPEG, base64).
    pub fn screenshot(&self) -> Result<String, String> {
        let r = self.call("Page.captureScreenshot", serde_json::json!({ "format": "jpeg", "quality": 80 }))?;
        r["data"].as_str().map(str::to_string).filter(|s| !s.is_empty()).ok_or("print vazio".into())
    }

    /// Title + URL + visible text (bounded).
    pub fn read(&self) -> Result<Value, String> {
        self.eval("({ titulo: document.title, url: location.href, texto: (document.body ? document.body.innerText : '').slice(0, 20000) })")
    }

    pub fn console(&self) -> Vec<String> {
        self.console.lock().iter().cloned().collect()
    }

    pub fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
        if let Some(mut c) = self.child.lock().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        // the job's KILL_ON_JOB_CLOSE takes the renderer/GPU children; then the profile can go
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.profile).is_ok() || !self.profile.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        self.close();
    }
}

fn push_console(c: &Mutex<VecDeque<String>>, s: String) {
    let mut q = c.lock();
    q.push_back(s.chars().take(500).collect());
    while q.len() > 50 {
        q.pop_front();
    }
}

/// `localhost:3000` → `http://localhost:3000`; anything with a scheme is left alone.
pub fn normalize_url(u: &str) -> String {
    let u = u.trim();
    if u.is_empty() {
        return "about:blank".into();
    }
    if u.contains("://") || u.starts_with("about:") || u.starts_with("data:") {
        return u.to_string();
    }
    let local = u.starts_with("localhost") || u.starts_with("127.") || u.starts_with("192.168.");
    format!("{}://{u}", if local { "http" } else { "https" })
}

/// Minimum time between two screen frames sent to the card (~8 frames/s): a page with any animation
/// would otherwise stream up to 60 frames/s and keep the canvas busy decoding images.
pub const FRAME_GAP: Duration = Duration::from_millis(125);

/// All portals, by card id.
#[derive(Default)]
pub struct Portals {
    map: Mutex<HashMap<String, Arc<Portal>>>,
}

impl Portals {
    pub fn get(&self, id: &str) -> Option<Arc<Portal>> {
        self.map.lock().get(id).filter(|p| p.alive()).cloned()
    }

    /// Existing live portal or a new one.
    pub fn ensure(&self, id: &str) -> Result<Arc<Portal>, String> {
        if let Some(p) = self.get(id) {
            return Ok(p);
        }
        let p = Portal::start(id)?;
        self.map.lock().insert(id.to_string(), p.clone());
        Ok(p)
    }

    pub fn close(&self, id: &str) {
        if let Some(p) = self.map.lock().remove(id) {
            p.close();
        }
    }
}

// ---------------------------------------------------------------- agent actions (MCP) and commands (front)

use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};

/// What an agent asked for, run on the portal of `card`. The card shows everything (screencast).
pub fn agent_action(app: &AppHandle, card: &str, acao: &str, args: &Value) -> Result<Value, String> {
    if crate::android::is_android(app, card, args) {
        return crate::android::agent_action(app, card, acao, args);
    }
    let ps = app.state::<Portals>();
    let running = || ps.get(card).ok_or_else(|| "O portal está fechado. Use portal_abrir primeiro.".to_string());
    match acao {
        "abrir" => {
            let p = ps.ensure(card)?;
            if let Some(d) = args["dispositivo"].as_str() {
                p.set_device(d)?;
            }
            let url = args["url"].as_str().unwrap_or("about:blank");
            p.navigate(url)?;
            let r = p.read()?;
            let dev = p.device.lock().key;
            let _ = app.emit("portal-estado", serde_json::json!({ "card": card, "url": r["url"], "device": dev, "aberto": true }));
            Ok(serde_json::json!({ "texto": format!("Aberto: {} ({}) no modo {}", r["titulo"].as_str().unwrap_or(""), r["url"].as_str().unwrap_or(""), device(dev).nome) }))
        }
        "print" => Ok(serde_json::json!({ "imagem": running()?.screenshot()? })),
        "clicar" => {
            let p = running()?;
            let (x, y) = match args["seletor"].as_str().filter(|s| !s.is_empty()) {
                Some(sel) => p.click_selector(sel)?,
                None => {
                    let (Some(x), Some(y)) = (args["x"].as_f64(), args["y"].as_f64()) else { return Err("diga o seletor ou x e y".into()) };
                    p.click_at(x, y)?;
                    (x, y)
                }
            };
            Ok(serde_json::json!({ "texto": format!("Cliquei em {x:.0},{y:.0}.") }))
        }
        "digitar" => {
            let p = running()?;
            p.type_text(args["texto"].as_str().unwrap_or(""), args["enter"].as_bool().unwrap_or(false))?;
            Ok(serde_json::json!({ "texto": "Digitado." }))
        }
        "ler" => {
            let r = running()?.read()?;
            Ok(serde_json::json!({ "texto": format!("Título: {}\nEndereço: {}\n\n{}", r["titulo"].as_str().unwrap_or(""), r["url"].as_str().unwrap_or(""), r["texto"].as_str().unwrap_or("")) }))
        }
        "console" => {
            let c = running()?.console();
            Ok(serde_json::json!({ "texto": if c.is_empty() { "Nenhum erro ou aviso no console.".to_string() } else { c.join("\n") } }))
        }
        "fechar" => {
            ps.close(card);
            let _ = app.emit("portal-estado", serde_json::json!({ "card": card, "aberto": false }));
            Ok(serde_json::json!({ "texto": "Portal fechado." }))
        }
        _ => Err(format!("ação desconhecida: {acao}")),
    }
}

fn frame_sink(on: Channel<String>) -> FrameSink {
    Box::new(move |b64| {
        let _ = on.send(b64);
    })
}

/// Front: open (or reattach to) the portal of a card and stream its screen into `on`.
#[tauri::command]
pub async fn portal_open(app: AppHandle, id: String, url: Option<String>, device: String, on: Channel<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ps = app.state::<Portals>();
        let fresh = ps.get(&id).is_none();
        let p = ps.ensure(&id)?;
        if fresh || p.device.lock().key != device {
            p.set_device(&device)?;
        }
        if let Some(u) = url.filter(|u| !u.trim().is_empty() && fresh) {
            p.navigate(&u)?;
        }
        p.start_screencast(frame_sink(on))?;
        p.read()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Front: the card was unmounted (window closed): stop streaming, keep the browser.
#[tauri::command]
pub async fn portal_detach(app: AppHandle, id: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        if let Some(p) = app.state::<Portals>().get(&id) {
            p.stop_screencast();
        }
    })
    .await;
}

#[tauri::command]
pub fn portal_alive(p: State<Portals>, id: String) -> bool {
    p.get(&id).is_some()
}

/// Front: address bar / back / reload / device.
#[tauri::command]
pub async fn portal_nav(app: AppHandle, id: String, acao: String, valor: Option<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = app.state::<Portals>().get(&id).ok_or("o portal está fechado")?;
        match acao.as_str() {
            "ir" => p.navigate(valor.as_deref().unwrap_or(""))?,
            "voltar" => {
                p.eval("history.back()")?;
                std::thread::sleep(Duration::from_millis(400));
            }
            "recarregar" => {
                p.call("Page.reload", serde_json::json!({}))?;
                std::thread::sleep(Duration::from_millis(400));
            }
            "dispositivo" => {
                p.set_device(valor.as_deref().unwrap_or("desktop"))?;
                p.stop_screencast();
            }
            _ => return Err(format!("ação desconhecida: {acao}")),
        }
        p.read()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Front: what the user does on the card image. x,y are in the shown image's pixels.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn portal_input(app: AppHandle, id: String, tipo: String, x: f64, y: f64, w: f64, h: f64, delta: Option<f64>, texto: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = app.state::<Portals>().get(&id).ok_or("o portal está fechado")?;
        let d = *p.device.lock();
        let (px, py) = to_page(x, y, w, h, &d);
        match tipo.as_str() {
            "clique" => p.click_at(px, py),
            "roda" => p.scroll(px, py, delta.unwrap_or(0.0)),
            "tecla" => p.key(texto.as_deref().unwrap_or("")),
            "texto" => p.type_text(texto.as_deref().unwrap_or(""), false),
            _ => Err(format!("tipo desconhecido: {tipo}")),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portal_close(app: AppHandle, id: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || app.state::<Portals>().close(&id)).await;
}

#[cfg(test)]
pub fn b64_decode_len(s: &str) -> usize {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(s).map(|b| b.len()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispositivos() {
        let i = device("iphone");
        assert_eq!((i.w, i.h, i.mobile), (393, 852, true));
        assert!(i.ua.contains("iPhone"));
        let g = device("galaxy");
        assert_eq!((g.w, g.h, g.mobile), (360, 780, true));
        assert!(g.ua.contains("Android"));
        let d = device("qualquer-coisa");
        assert_eq!((d.key, d.w, d.mobile), ("desktop", 1280, false));
    }

    #[test]
    fn coordenadas_do_cartao_para_a_pagina() {
        let i = device("iphone");
        // image shown at 196.5 x 426 (half size): center → center
        let (x, y) = to_page(98.25, 213.0, 196.5, 426.0, &i);
        assert!((x - 196.5).abs() < 0.01 && (y - 426.0).abs() < 0.01, "{x},{y}");
        // clamps outside clicks into the page
        let (x, y) = to_page(-10.0, 9999.0, 196.5, 426.0, &i);
        assert_eq!((x, y), (0.0, 852.0));
    }

    #[test]
    fn porta_do_devtools() {
        assert_eq!(parse_active_port("51234\n/devtools/browser/abc"), Some(51234));
        assert_eq!(parse_active_port(""), None);
        assert_eq!(parse_active_port("lixo"), None);
    }

    #[test]
    fn alvo_da_pagina() {
        let j = r#"[{"type":"service_worker","webSocketDebuggerUrl":"ws://x/sw"},{"type":"page","webSocketDebuggerUrl":"ws://127.0.0.1:5/devtools/page/AB"}]"#;
        assert_eq!(page_ws(j).as_deref(), Some("ws://127.0.0.1:5/devtools/page/AB"));
        assert_eq!(page_ws("[]"), None);
        assert_eq!(page_ws("{"), None);
    }
}

#[cfg(test)]
mod real {
    use super::*;

    fn edges_with(tag: &str) -> usize {
        let out = Command::new("powershell")
            .args(["-NoProfile", "-Command", &format!("@(Get-CimInstance Win32_Process -Filter \"Name='msedge.exe'\" | Where-Object {{ $_.CommandLine -like '*{tag}*' }}).Count")])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
    }

    /// Bench for the canvas animations: main-thread time per second for each Clawd version.
    /// BANCADA=<full path of docs/bancadas/clawd.html> cargo test --lib custo_do_clawd -- --ignored --nocapture
    /// Result 23/11/2026: ~3 ms/s for 7 animated Clawds (0.3% of a core), not worth optimizing.
    #[test]
    #[ignore]
    fn custo_do_clawd() {
        let path = std::env::var("BANCADA").expect("BANCADA = caminho do html");
        let ps = Portals::default();
        let p = ps.ensure("bancada").expect("abriu o Edge");
        p.set_device("desktop").unwrap();
        p.navigate(&format!("file:///{}", path.replace('\\', "/"))).unwrap();
        p.call("Performance.enable", serde_json::json!({})).unwrap();
        let metric = |p: &Portal| -> (f64, f64, f64) {
            let r = p.call("Performance.getMetrics", serde_json::json!({})).unwrap();
            let get = |n: &str| r["metrics"].as_array().unwrap().iter().find(|m| m["name"] == n).and_then(|m| m["value"].as_f64()).unwrap_or(0.0);
            (get("TaskDuration"), get("RecalcStyleDuration"), get("LayoutDuration"))
        };
        for tipo in ["hoje", "nada", "nova", "hoje", "nada", "nova"] {
            let n = p.eval(&format!("montar('{tipo}')")).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            let a = metric(&p);
            std::thread::sleep(Duration::from_secs(4));
            let b = metric(&p);
            println!("{tipo:>5}: {n} clawds | thread principal {:.1} ms/s | estilo {:.1} ms/s | layout {:.1} ms/s", (b.0 - a.0) * 250.0, (b.1 - a.1) * 250.0, (b.2 - a.2) * 250.0);
        }
        drop(p);
        ps.close("bancada");
    }

    #[test]
    #[ignore = "abre um Edge headless de verdade"]
    fn portal_de_verdade() {
        let ps = Portals::default();
        let p = ps.ensure("teste-portal").expect("abriu o Edge");
        println!("edges do portal rodando: {}", edges_with("ilha-portal-teste-portal"));
        let html = "data:text/html,<meta name=viewport content='width=device-width'><title>Teste</title><button id=b onclick=\"document.body.insertAdjacentHTML('beforeend','<p>clicou!</p>')\">Entrar</button><input id=i>";
        p.navigate(html).unwrap();
        let (x, y) = p.click_selector("#b").unwrap();
        println!("clicou em {x:.0},{y:.0}");
        p.click_selector("#i").unwrap();
        p.type_text("olá portal", false).unwrap();
        let r = p.read().unwrap();
        println!("ler: titulo={} texto={:?}", r["titulo"], r["texto"]);
        assert!(r["texto"].as_str().unwrap().contains("clicou!"));
        assert_eq!(p.eval("document.getElementById('i').value").unwrap(), "olá portal");
        let shot = p.screenshot().unwrap();
        println!("print: {} bytes", b64_decode_len(&shot));
        assert!(b64_decode_len(&shot) > 1000);
        p.set_device("iphone").unwrap();
        let w = p.eval("window.innerWidth").unwrap();
        let ua = p.eval("navigator.userAgent").unwrap();
        println!("iphone: innerWidth={w} ua={}", &ua.as_str().unwrap()[..40]);
        assert_eq!(w, 393);
        assert_eq!(p.eval("screen.width").unwrap(), 393);
        p.click_selector("#b").unwrap(); // touch path
        assert_eq!(p.eval("document.querySelectorAll('p').length").unwrap(), 2);
        p.eval("console.error('erro de teste')").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        println!("console: {:?}", p.console());
        assert!(p.console().iter().any(|c| c.contains("erro de teste")));
        let frames = Arc::new(AtomicU64::new(0));
        let f2 = frames.clone();
        p.start_screencast(Box::new(move |_| {
            f2.fetch_add(1, Ordering::SeqCst);
        }))
        .unwrap();
        p.eval("document.body.style.background='red'").unwrap();
        std::thread::sleep(Duration::from_millis(1200));
        p.stop_screencast();
        println!("quadros do screencast: {}", frames.load(Ordering::SeqCst));
        assert!(frames.load(Ordering::SeqCst) > 0);
        // a page that never stops animating: the card must get at most ~8 frames/s, not 60
        p.eval("document.body.innerHTML='<div id=a style=\"width:200px;height:200px;background:blue\"></div>';(function f(t){a.style.transform='rotate('+(t/5)+'deg)';requestAnimationFrame(f)})(0)").unwrap();
        frames.store(0, Ordering::SeqCst);
        let f3 = frames.clone();
        p.start_screencast(Box::new(move |_| {
            f3.fetch_add(1, Ordering::SeqCst);
        }))
        .unwrap();
        std::thread::sleep(Duration::from_millis(2000));
        p.stop_screencast();
        let n = frames.load(Ordering::SeqCst);
        println!("quadros em 2 s com animação contínua: {n}");
        assert!(n >= 4, "a tela parou de chegar: {n}");
        assert!(n <= 20, "quadros demais (limite ~8/s): {n}");
        drop(p);
        ps.close("teste-portal");
        std::thread::sleep(Duration::from_millis(800));
        let left = edges_with("ilha-portal-teste-portal");
        println!("edges do portal depois de fechar: {left}");
        assert_eq!(left, 0);
    }
}
