//! Portal Android (P3): a real Android (the Ilha's own emulator, or a USB phone) inside a portal card.
//! Everything lives in `%LOCALAPPDATA%\Ilha\android` (SDK, JRE, AVD). The emulator runs without a window;
//! its screen goes to the card as PNG frames (`screencap`), touches/keys go back through `adb shell input`.
//! It only runs while a card uses it; closing the last one stops it (and the adb server).

use base64::Engine;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager};

/// A visible text on the Android screen and the point to tap it.
pub type UiItem = (String, (i64, i64));

const NO_WINDOW: u32 = 0x0800_0000;
const B64: base64::engine::general_purpose::GeneralPurpose = base64::engine::general_purpose::STANDARD;
pub const AVD: &str = "IlhaBox";
pub const IMAGE: &str = "system-images;android-34;google_apis;x86_64";
const SERIAL: &str = "emulator-5554";
/// RAM given to the Android (MB): the user's PC is tight, keep it lean.
const RAM_MB: &str = "1536";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Aparelho {
    pub serial: String,
    /// "device" (pronto), "unauthorized" (aceitar no celular), "offline"
    pub estado: String,
    pub modelo: String,
    pub emulador: bool,
}

// ---------------------------------------------------------------- pure helpers (tested)

/// Parses `adb devices -l`.
pub fn parse_devices(out: &str) -> Vec<Aparelho> {
    out.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("List of devices") && !l.starts_with('*'))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let serial = it.next()?.to_string();
            let estado = it.next()?.to_string();
            let modelo = l
                .split_whitespace()
                .find_map(|t| t.strip_prefix("model:"))
                .unwrap_or(&serial)
                .replace('_', " ");
            Some(Aparelho { emulador: serial.starts_with("emulator-"), serial, estado, modelo })
        })
        .collect()
}

/// Parses `adb shell wm size`; an override (what apps see) wins over the physical size.
pub fn parse_wm_size(out: &str) -> Option<(u32, u32)> {
    let read = |prefix: &str| {
        out.lines().find_map(|l| {
            let (w, h) = l.trim().strip_prefix(prefix)?.trim().split_once('x')?;
            Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
        })
    };
    read("Override size:").or_else(|| read("Physical size:"))
}

/// Width/height from a PNG header (IHDR).
pub fn png_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 24 || &b[1..4] != b"PNG" {
        return None;
    }
    let w = u32::from_be_bytes(b[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(b[20..24].try_into().ok()?);
    Some((w, h))
}

fn base(serial: &str) -> Vec<String> {
    ["-s", serial, "shell", "input"].iter().map(|s| s.to_string()).collect()
}

pub fn tap_args(serial: &str, x: f64, y: f64) -> Vec<String> {
    let mut a = base(serial);
    a.extend(["tap".into(), format!("{}", x.round().max(0.0) as i64), format!("{}", y.round().max(0.0) as i64)]);
    a
}

pub fn swipe_args(serial: &str, x: f64, y1: f64, y2: f64, ms: u32) -> Vec<String> {
    let mut a = base(serial);
    let n = |v: f64| format!("{}", v.round().max(0.0) as i64);
    a.extend(["swipe".into(), n(x), n(y1), n(x), n(y2), ms.to_string()]);
    a
}

/// `input text` only takes ASCII: Portuguese accents are folded (á → a, ç → c).
pub fn fold(c: char) -> char {
    match c {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        'Á' | 'À' | 'Â' | 'Ã' | 'Ä' => 'A',
        'É' | 'È' | 'Ê' | 'Ë' => 'E',
        'Í' | 'Ì' | 'Î' | 'Ï' => 'I',
        'Ó' | 'Ò' | 'Ô' | 'Õ' | 'Ö' => 'O',
        'Ú' | 'Ù' | 'Û' | 'Ü' => 'U',
        'Ç' => 'C',
        'Ñ' => 'N',
        c => c,
    }
}

/// `input text` goes through the device's sh: spaces become %s and metacharacters are escaped.
pub fn text_args(serial: &str, text: &str) -> Vec<String> {
    let mut t = String::new();
    for c in text.chars().map(fold) {
        match c {
            ' ' => t.push_str("%s"),
            '&' | '|' | ';' | '<' | '>' | '(' | ')' | '$' | '`' | '\\' | '"' | '\'' | '*' | '?' | '~' | '#' | '!' | '[' | ']' | '{' | '}' | '%' => {
                t.push('\\');
                t.push(c);
            }
            c if c.is_ascii() && !c.is_ascii_control() => t.push(c),
            _ => {}
        }
    }
    let mut a = base(serial);
    a.extend(["text".into(), t]);
    a
}

/// Named keys → Android keycodes.
pub fn key_args(serial: &str, key: &str) -> Option<Vec<String>> {
    let code = match key.to_lowercase().as_str() {
        "voltar" | "back" | "escape" => 4,
        "inicio" | "início" | "home" => 3,
        "apps" | "recentes" => 187,
        "enter" => 66,
        "apagar" | "backspace" => 67,
        "delete" => 112,
        "tab" => 61,
        "cima" | "arrowup" => 19,
        "baixo" | "arrowdown" => 20,
        "esquerda" | "arrowleft" => 21,
        "direita" | "arrowright" => 22,
        "energia" | "power" => 26,
        _ => return None,
    };
    let mut a = base(serial);
    a.extend(["keyevent".into(), code.to_string()]);
    Some(a)
}

/// Single-quote for the device's sh (adb shell joins the args and runs them through sh).
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// localhost URLs need `adb reverse` so the Android reaches the PC's server: which port?
pub fn local_port(url: &str) -> Option<u16> {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next()?;
    let (name, port) = match host.rsplit_once(':') {
        Some((n, p)) => (n, p.parse().ok()?),
        None => (host, if url.starts_with("https") { 443 } else { 80 }),
    };
    (name == "localhost" || name == "127.0.0.1").then_some(port)
}

/// Sets `key=value` in an AVD config.ini (replacing or appending).
pub fn set_ini(text: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.split_once('=').map(|(k, _)| k.trim() == key).unwrap_or(false) {
                found = true;
                format!("{key}={value}")
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        out.push(format!("{key}={value}"));
    }
    out.join("\n") + "\n"
}

fn unescape_xml(s: &str) -> String {
    s.replace("&#10;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn attr<'a>(node: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let i = node.find(&key)? + key.len();
    let j = node[i..].find('"')?;
    Some(&node[i..i + j])
}

/// What is on the screen (uiautomator dump): visible texts / descriptions with their centers.
pub fn parse_ui(xml: &str) -> Vec<UiItem> {
    let mut v = Vec::new();
    for node in xml.split("<node").skip(1) {
        let label = [attr(node, "text"), attr(node, "content-desc")]
            .into_iter()
            .flatten()
            .map(unescape_xml)
            .map(|s| s.trim().to_string())
            .find(|s| !s.is_empty());
        let Some(label) = label else { continue };
        let Some(b) = attr(node, "bounds") else { continue };
        let n: Vec<i64> = b.split(|c: char| !c.is_ascii_digit() && c != '-').filter(|s| !s.is_empty()).filter_map(|s| s.parse().ok()).collect();
        // zero-size = off the screen (further down the page): nothing to tap there
        if n.len() == 4 && n[2] > n[0] && n[3] > n[1] {
            let item = (label, ((n[0] + n[2]) / 2, (n[1] + n[3]) / 2));
            if !v.contains(&item) {
                v.push(item);
            }
        }
    }
    v
}

/// A label on one line, cut at `max` characters.
fn one_line(s: &str, max: usize) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > max {
        t.chars().take(max).collect::<String>() + "…"
    } else {
        t
    }
}

/// Tab ids from Chrome's DevTools `/json/list`.
pub fn page_ids(json: &str) -> Vec<String> {
    serde_json::from_str::<Vec<Value>>(json)
        .unwrap_or_default()
        .iter()
        .filter(|t| t["type"] == "page")
        .filter_map(|t| t["id"].as_str().map(str::to_string))
        .collect()
}

/// Local port forwarded to the Android Chrome's DevTools (only while the Android is on).
const DEVTOOLS_PORT: u16 = 47900;


// ---------------------------------------------------------------- the Ilha's SDK

/// The SDK with the emulator: the IlhaBox's own, else Android Studio's.
pub fn sdk_root() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    let own = local.join(r"IlhaBox\android");
    let mut list = vec![own.clone()];
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(v) = std::env::var(var) {
            list.push(PathBuf::from(v));
        }
    }
    list.push(local.join(r"Android\Sdk"));
    list.into_iter().find(|d| d.join(r"emulator\emulator.exe").is_file()).unwrap_or(own)
}
fn avd_home() -> PathBuf {
    sdk_root().join("avd")
}
fn emulator_exe() -> PathBuf {
    sdk_root().join(r"emulator\emulator.exe")
}

/// The same adb the phone panel uses (the SDK one): two adb versions kill each other's server.
pub fn find_adb() -> Option<PathBuf> {
    crate::adb::find_adb()
}

fn sdk_cmd(exe: &Path) -> Command {
    let root = sdk_root();
    let mut c = Command::new(exe);
    c.env("ANDROID_SDK_ROOT", &root)
        .env("ANDROID_HOME", &root)
        .env("ANDROID_AVD_HOME", avd_home())
        .creation_flags(NO_WINDOW);
    if root.join("jre").is_dir() {
        c.env("JAVA_HOME", root.join("jre"));
    }
    c
}

fn adb_exe() -> Result<PathBuf, String> {
    find_adb().ok_or_else(|| "O adb não está instalado (ferramentas do Android).".to_string())
}

/// Runs adb, returns stdout bytes.
fn adb_raw(args: &[String]) -> Result<Vec<u8>, String> {
    let out = sdk_cmd(&adb_exe()?).args(args).stdin(Stdio::null()).output().map_err(|e| format!("adb: {e}"))?;
    if !out.status.success() && out.stdout.is_empty() {
        return Err(format!("adb: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(out.stdout)
}

fn adb(args: &[&str]) -> Result<String, String> {
    let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    adb_raw(&v).map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn shell(serial: &str, cmd: &str) -> Result<String, String> {
    adb(&["-s", serial, "shell", cmd])
}

/// Creates the "Ilha" AVD once (lean: 2 GB RAM, 720x1520, no audio).
pub fn ensure_avd() -> Result<(), String> {
    let dir = avd_home();
    let ini = dir.join(format!("{AVD}.avd")).join("config.ini");
    if !ini.is_file() {
        let mgr = sdk_root().join(r"cmdline-tools\latest\bin\avdmanager.bat");
        if !mgr.is_file() || !sdk_root().join(IMAGE.replace(';', "\\")).is_dir() {
            return Err("O Android ainda não foi instalado neste PC (falta o emulador ou a imagem).".into());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut c = sdk_cmd(&mgr);
        c.args(["create", "avd", "-n", AVD, "-k", IMAGE, "-d", "pixel_6", "--force", "-p"]).arg(dir.join(format!("{AVD}.avd")));
        let mut ch = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        if let Some(mut i) = ch.stdin.take() {
            use std::io::Write;
            let _ = i.write_all(b"no\n"); // "custom hardware profile?" → no
        }
        let out = ch.wait_with_output().map_err(|e| e.to_string())?;
        if !ini.is_file() {
            return Err(format!("Não consegui criar o Android: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    let mut t = std::fs::read_to_string(&ini).map_err(|e| e.to_string())?;
    for (k, v) in [
        ("hw.ramSize", RAM_MB),
        ("vm.heapSize", "256"),
        ("hw.lcd.width", "720"),
        ("hw.lcd.height", "1520"),
        ("hw.lcd.density", "320"),
        ("skin.name", "720x1520"),
        ("skin.path", "_no_skin"),
        ("showDeviceFrame", "no"),
        ("hw.keyboard", "yes"),
        ("hw.audioInput", "no"),
        ("hw.audioOutput", "no"),
        ("hw.camera.back", "none"),
        ("hw.camera.front", "none"),
        ("fastboot.forceColdBoot", "no"),
        ("fastboot.forceFastBoot", "yes"),
        ("hw.cpu.ncore", "4"),
    ] {
        t = set_ini(&t, k, v);
    }
    std::fs::write(&ini, t).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- the running emulator

struct Emu {
    child: Mutex<Child>,
    job: Mutex<Option<crate::job::Job>>,
    size: Mutex<(u32, u32)>,
}

impl Emu {
    fn alive(&self) -> bool {
        matches!(self.child.lock().try_wait(), Ok(None))
    }
}

/// Shared Android state (one emulator for all Android cards).
#[derive(Default)]
pub struct Android {
    emu: Mutex<Option<Arc<Emu>>>,
    boot: Mutex<()>,
    cards: Mutex<HashSet<String>>,
    stream: Arc<AtomicU64>,
    /// Last time someone used it (touch, typing, address, agent action), in seconds since UNIX_EPOCH.
    last_use: AtomicU64,
    watchdog: std::sync::atomic::AtomicBool,
}

/// Turned off by itself after this long without use (the emulator costs ~2 cores and ~1.5–3 GB).
pub const IDLE_OFF: Duration = Duration::from_secs(15 * 60);

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Unused for longer than `limit`?
pub fn idle_expired(last_use: u64, now: u64, limit: Duration) -> bool {
    now.saturating_sub(last_use) >= limit.as_secs()
}

fn booted(serial: &str) -> bool {
    shell(serial, "getprop sys.boot_completed").map(|s| s.trim() == "1").unwrap_or(false)
}

impl Android {
    fn running(&self) -> Option<Arc<Emu>> {
        self.emu.lock().clone().filter(|e| e.alive())
    }

    /// Starts (or reuses) the emulator and waits until Android finished booting.
    fn ensure(&self, progress: &dyn Fn(&str)) -> Result<Arc<Emu>, String> {
        let _one = self.boot.lock(); // only one boot at a time
        if let Some(e) = self.running() {
            if booted(SERIAL) {
                return Ok(e);
            }
        }
        if !emulator_exe().is_file() {
            return Err("O emulador Android ainda não foi instalado neste PC.".into());
        }
        ensure_avd()?;
        progress("Ligando o Android… (a primeira vez leva 1 a 2 minutos)");
        let _ = adb(&["start-server"]);
        match self.boot_with("host") {
            Ok(e) => Ok(e),
            // no usable graphics card: draw on the processor (slower, but works)
            Err(e) if e.starts_with("O emulador fechou") => self.boot_with("swiftshader_indirect"),
            Err(e) => Err(e),
        }
    }

    fn boot_with(&self, gpu: &str) -> Result<Arc<Emu>, String> {
        let log = std::fs::File::create(sdk_root().join("emulator.log")).map_err(|e| e.to_string())?;
        let child = sdk_cmd(&emulator_exe())
            .args(["-avd", AVD, "-port", "5554", "-no-window", "-no-audio", "-no-boot-anim", "-memory", RAM_MB, "-no-metrics", "-gpu", gpu, "-feature", "-Vulkan"])
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log)
            .spawn()
            .map_err(|e| format!("Não consegui abrir o emulador: {e}"))?;
        let job = crate::job::Job::new();
        if let Some(j) = &job {
            j.add_child(&child);
        }
        let emu = Arc::new(Emu { child: Mutex::new(child), job: Mutex::new(job), size: Mutex::new((720, 1520)) });
        *self.emu.lock() = Some(emu.clone());
        let t0 = Instant::now();
        while !booted(SERIAL) {
            if !emu.alive() {
                let tail = std::fs::read_to_string(sdk_root().join("emulator.log")).unwrap_or_default();
                let last: Vec<&str> = tail.lines().rev().take(4).collect();
                return Err(format!("O emulador fechou sozinho. Últimas linhas: {}", last.into_iter().rev().collect::<Vec<_>>().join(" | ")));
            }
            if t0.elapsed() > Duration::from_secs(300) {
                self.stop();
                return Err("O Android demorou demais para ligar (5 min).".into());
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
        // lighter and snappier: no animations; Chrome without the first-run screens
        for c in [
            "settings put global window_animation_scale 0",
            "settings put global transition_animation_scale 0",
            "settings put global animator_duration_scale 0",
            // "isn't responding" dialogs only block the screen right after boot
            "settings put global hide_error_dialogs 1",
            "echo '_ --disable-fre --no-default-browser-check --no-first-run' > /data/local/tmp/chrome-command-line",
            "am set-debug-app --persistent com.android.chrome",
            "pm grant com.android.chrome android.permission.POST_NOTIFICATIONS",
        ] {
            let _ = shell(SERIAL, c);
        }
        if let Ok(s) = shell(SERIAL, "wm size") {
            if let Some(sz) = parse_wm_size(&s) {
                *emu.size.lock() = sz;
            }
        }
        Ok(emu)
    }

    /// Graceful stop (saves the quick-boot snapshot), then the job kills whatever is left.
    fn stop(&self) {
        self.stream.fetch_add(1, Ordering::SeqCst);
        let Some(e) = self.emu.lock().take() else { return };
        // headless emulators don't save on exit by themselves: save now, so the next start takes seconds
        let _ = adb(&["-s", SERIAL, "emu", "avd", "snapshot", "save", "default_boot"]);
        let _ = adb(&["-s", SERIAL, "emu", "kill"]);
        let t0 = Instant::now();
        while e.alive() && t0.elapsed() < Duration::from_secs(25) {
            std::thread::sleep(Duration::from_millis(300));
        }
        if e.alive() {
            let _ = e.child.lock().kill();
        }
        e.job.lock().take();
    }

    fn screencap(&self) -> Result<Vec<u8>, String> {
        let b = adb_raw(&["-s".into(), SERIAL.into(), "exec-out".into(), "screencap".into(), "-p".into()])?;
        let sz = png_size(&b).ok_or("o Android não devolveu a imagem da tela")?;
        if let Some(e) = self.running() {
            *e.size.lock() = sz;
        }
        Ok(b)
    }

    /// Streams the screen to the card (only one stream at a time; a newer one replaces it).
    fn start_stream(self: &Arc<Self>, on: Channel<String>) {
        let gen = self.stream.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        let _ = std::thread::Builder::new().name("android-tela".into()).spawn(move || {
            let mut last = 0u64;
            while me.stream.load(Ordering::SeqCst) == gen && me.running().is_some() {
                if let Ok(b) = me.screencap() {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    b.hash(&mut h);
                    let hv = h.finish();
                    if hv != last {
                        last = hv;
                        if on.send(B64.encode(&b)).is_err() {
                            break;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
    }

    fn touch(&self) {
        self.last_use.store(now_secs(), Ordering::SeqCst);
    }

    /// One watcher per app: turns the Android off after `IDLE_OFF` without use and tells the cards.
    fn watch(self: &Arc<Self>, app: &AppHandle) {
        if self.watchdog.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let app = app.clone();
        let _ = std::thread::Builder::new().name("android-ocioso".into()).spawn(move || loop {
            std::thread::sleep(Duration::from_secs(30));
            if me.running().is_some() && idle_expired(me.last_use.load(Ordering::SeqCst), now_secs(), IDLE_OFF) {
                let cards: Vec<String> = me.cards.lock().drain().collect();
                me.stop();
                for c in cards {
                    let _ = app.emit("portal-estado", json!({ "card": c, "device": "android", "aberto": false }));
                }
            }
        });
    }

    fn stop_stream(&self) {
        self.stream.fetch_add(1, Ordering::SeqCst);
    }

    fn size(&self) -> (f64, f64) {
        let (w, h) = self.running().map(|e| *e.size.lock()).unwrap_or((720, 1520));
        (w as f64, h as f64)
    }

    fn open_url(&self, url: &str) -> Result<String, String> {
        let u = crate::portal::normalize_url(url);
        if let Some(p) = local_port(&u) {
            let _ = adb(&["-s", SERIAL, "reverse", &format!("tcp:{p}"), &format!("tcp:{p}")]);
        }
        let chrome = shell(SERIAL, "pm path com.android.chrome").map(|s| s.contains("package:")).unwrap_or(false);
        // one tab only: each address would otherwise pile up a new tab (and RAM) in Chrome
        if chrome && adb(&["-s", SERIAL, "forward", &format!("tcp:{DEVTOOLS_PORT}"), "localabstract:chrome_devtools_remote"]).is_ok() {
            if let Some(list) = crate::portal::http_get(DEVTOOLS_PORT, "/json/list") {
                for id in page_ids(&list) {
                    let _ = crate::portal::http_get(DEVTOOLS_PORT, &format!("/json/close/{id}"));
                }
            }
        }
        // a Chrome that was not running ignores the first address it gets: send it again once it is up
        let cold = chrome && shell(SERIAL, "pidof com.android.chrome").map(|s| s.trim().is_empty()).unwrap_or(true);
        // same application id = Chrome reuses the same tab instead of opening a new one each time
        let cmd = format!(
            "am start -a android.intent.action.VIEW -d {}{}",
            sh_quote(&u),
            if chrome { " -p com.android.chrome --es com.android.browser.application_id ilha --ez create_new_tab false" } else { "" }
        );
        let out = shell(SERIAL, &cmd)?;
        if out.contains("Error") {
            return Err(format!("Não consegui abrir: {}", out.trim()));
        }
        if cold {
            std::thread::sleep(Duration::from_secs(4));
            let _ = shell(SERIAL, &cmd);
            // the resend may leave a second tab: keep only the newest (listed first)
            std::thread::sleep(Duration::from_millis(1500));
            if adb(&["-s", SERIAL, "forward", &format!("tcp:{DEVTOOLS_PORT}"), "localabstract:chrome_devtools_remote"]).is_ok() {
                if let Some(list) = crate::portal::http_get(DEVTOOLS_PORT, "/json/list") {
                    for id in page_ids(&list).iter().skip(1) {
                        let _ = crate::portal::http_get(DEVTOOLS_PORT, &format!("/json/close/{id}"));
                    }
                }
            }
        }
        Ok(u)
    }

    fn ui(&self) -> Result<Vec<UiItem>, String> {
        // Chrome fills the page's texts in a moment after it loads: an empty "Web View" means "not yet"
        for _ in 0..4 {
            let v = self.ui_once()?;
            if !v.iter().any(|(l, _)| l == "Web View") {
                return Ok(v);
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
        self.ui_once()
    }

    fn ui_once(&self) -> Result<Vec<UiItem>, String> {
        // uiautomator sometimes answers "null root node" while the screen changes: try again.
        // The old dump is deleted first, so a failure never returns a stale screen.
        let _ = shell(SERIAL, "rm -f /sdcard/ilha-ui.xml");
        let mut ok = false;
        for _ in 0..6 {
            if shell(SERIAL, "uiautomator dump /sdcard/ilha-ui.xml").map(|o| o.contains("dumped")).unwrap_or(false) {
                ok = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(1000));
        }
        if !ok {
            return Err("Não consegui ler a tela do Android agora (ela estava mudando). Tente de novo ou use portal_print.".into());
        }
        let xml = adb(&["-s", SERIAL, "exec-out", "cat", "/sdcard/ilha-ui.xml"])?;
        Ok(parse_ui(&xml))
    }

    fn run(args: Vec<String>) -> Result<(), String> {
        adb_raw(&args).map(|_| ())
    }
}

// ---------------------------------------------------------------- status (for the card)

#[derive(Debug, Serialize)]
pub struct AndroidStatus {
    /// adb found (Ilha copy, SDK, ANDROID_HOME or PATH)
    pub adb: Option<String>,
    pub aparelhos: Vec<Aparelho>,
    /// the Ilha's own emulator is installed
    pub emulador: bool,
    /// what is still missing, in plain Portuguese, for the card
    pub falta: Vec<String>,
}

pub fn status_now() -> AndroidStatus {
    let emulador = emulator_exe().is_file() && sdk_root().join(IMAGE.replace(';', "\\")).is_dir();
    let Some(exe) = find_adb() else {
        return AndroidStatus { adb: None, aparelhos: vec![], emulador, falta: vec!["Instalar as ferramentas do Android (adb).".into()] };
    };
    let aparelhos = sdk_cmd(&exe)
        .args(["devices", "-l"])
        .output()
        .map(|o| parse_devices(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    let mut falta = vec![];
    if !emulador && aparelhos.is_empty() {
        falta.push("Conectar um celular com \"Depuração USB\" ligada, ou instalar o emulador.".into());
    }
    AndroidStatus { adb: Some(exe.display().to_string()), aparelhos, emulador, falta }
}

#[tauri::command]
pub async fn android_status() -> Result<AndroidStatus, String> {
    tauri::async_runtime::spawn_blocking(status_now).await.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- commands (front)

fn state(app: &AppHandle) -> Arc<Android> {
    app.state::<Arc<Android>>().inner().clone()
}

fn progress(app: &AppHandle, card: &str) -> impl Fn(&str) {
    let app = app.clone();
    let card = card.to_string();
    move |t: &str| {
        let _ = app.emit("android-estado", json!({ "card": card, "texto": t }));
    }
}

/// Front: turn on (or reattach to) the Android of a card and stream its screen into `on`.
#[tauri::command]
pub async fn android_open(app: AppHandle, id: String, url: Option<String>, on: Channel<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let a = state(&app);
        a.touch();
        a.watch(&app);
        a.ensure(&progress(&app, &id))?;
        a.touch();
        a.cards.lock().insert(id.clone());
        if let Some(u) = url.filter(|u| !u.trim().is_empty()) {
            a.open_url(&u)?;
        }
        a.start_stream(on);
        Ok(json!({ "ok": true }))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn android_alive(app: AppHandle, id: String) -> bool {
    let a = state(&app);
    a.running().is_some() && a.cards.lock().contains(&id)
}

/// Front: the card was unmounted: stop streaming, keep the Android.
#[tauri::command]
pub fn android_detach(app: AppHandle) {
    state(&app).stop_stream();
}

/// Front: address bar / back / home / apps.
#[tauri::command]
pub async fn android_nav(app: AppHandle, acao: String, valor: Option<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let a = state(&app);
        a.running().ok_or("o Android está desligado")?;
        a.touch();
        match acao.as_str() {
            "ir" => return a.open_url(valor.as_deref().unwrap_or("")).map(|u| json!({ "url": u })),
            k => Android::run(key_args(SERIAL, k).ok_or_else(|| format!("ação desconhecida: {acao}"))?)?,
        }
        Ok(json!({}))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Front: what the user does on the card image. x,y are in the shown image's pixels.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn android_input(app: AppHandle, tipo: String, x: f64, y: f64, w: f64, h: f64, delta: Option<f64>, texto: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let a = state(&app);
        a.running().ok_or("o Android está desligado")?;
        a.touch();
        let (dw, dh) = a.size();
        let (px, py) = (x * dw / w.max(1.0), y * dh / h.max(1.0));
        match tipo.as_str() {
            "clique" => Android::run(tap_args(SERIAL, px, py)),
            "roda" => {
                // wheel down = finger goes up
                let d = delta.unwrap_or(0.0).signum() * dh * 0.3;
                Android::run(swipe_args(SERIAL, px, py, (py - d).clamp(1.0, dh - 1.0), 180))
            }
            "tecla" => match key_args(SERIAL, texto.as_deref().unwrap_or("")) {
                Some(k) => Android::run(k),
                None => Ok(()),
            },
            "texto" => Android::run(text_args(SERIAL, texto.as_deref().unwrap_or(""))),
            _ => Err(format!("tipo desconhecido: {tipo}")),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Front: the card stopped using the Android. The last one turns it off (frees the RAM).
#[tauri::command]
pub async fn android_close(app: AppHandle, id: String) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let a = state(&app);
        let empty = {
            let mut c = a.cards.lock();
            c.remove(&id);
            c.is_empty()
        };
        if empty {
            a.stop();
        }
    })
    .await;
}

// ---------------------------------------------------------------- agent actions (MCP)

/// Is this portal card in Android mode? (the agent's `dispositivo`, else the card's saved device)
pub fn is_android(app: &AppHandle, card: &str, args: &Value) -> bool {
    if let Some(d) = args["dispositivo"].as_str() {
        return d == "android";
    }
    if state(app).cards.lock().contains(card) {
        return true;
    }
    let doc = crate::orq::orq_load(app.clone());
    doc["cards"].as_array().into_iter().flatten().any(|c| c["id"] == card && c["device"] == "android")
}

pub fn agent_action(app: &AppHandle, card: &str, acao: &str, args: &Value) -> Result<Value, String> {
    let a = state(app);
    a.touch();
    a.watch(app);
    let on = || a.running().ok_or_else(|| "O Android está desligado. Use portal_abrir primeiro.".to_string());
    match acao {
        "abrir" => {
            let show = progress(app, card);
            a.ensure(&show)?;
            a.cards.lock().insert(card.to_string());
            // the card switches to Android and starts showing the screen
            let _ = app.emit("portal-estado", json!({ "card": card, "device": "android", "aberto": true }));
            let u = a.open_url(args["url"].as_str().unwrap_or(""))?;
            std::thread::sleep(Duration::from_millis(1500));
            Ok(json!({ "texto": format!("Aberto no Android: {u}. A tela tem {}x{} pixels; use portal_ler para ver os textos e onde tocar.", a.size().0, a.size().1) }))
        }
        "print" => Ok(json!({ "imagem": B64.encode(a.screencap()?), "mime": "image/png" })),
        "clicar" => {
            on()?;
            let (x, y) = match args["seletor"].as_str().filter(|s| !s.trim().is_empty()) {
                Some(sel) => {
                    let s = sel.to_lowercase();
                    let ui = a.ui()?;
                    let hit = ui.iter().find(|(l, _)| l.to_lowercase() == s).or_else(|| ui.iter().find(|(l, _)| l.to_lowercase().contains(&s)));
                    let (_, (x, y)) = hit.ok_or_else(|| format!("Não achei \"{sel}\" na tela do Android. No Android, \"seletor\" é o texto visível (veja com portal_ler) ou use x e y."))?;
                    (*x as f64, *y as f64)
                }
                None => {
                    let (Some(x), Some(y)) = (args["x"].as_f64(), args["y"].as_f64()) else { return Err("diga o texto (seletor) ou x e y".into()) };
                    (x, y)
                }
            };
            Android::run(tap_args(SERIAL, x, y))?;
            Ok(json!({ "texto": format!("Toquei em {x:.0},{y:.0}.") }))
        }
        "digitar" => {
            on()?;
            Android::run(text_args(SERIAL, args["texto"].as_str().unwrap_or("")))?;
            if args["enter"].as_bool().unwrap_or(false) {
                Android::run(key_args(SERIAL, "enter").unwrap_or_default())?;
            }
            Ok(json!({ "texto": "Digitado (no Android, acentos viram letras sem acento)." }))
        }
        "ler" => {
            on()?;
            let ui = a.ui()?;
            let (w, h) = a.size();
            const MAX: usize = 120;
            let mut linhas: Vec<String> = ui.iter().take(MAX).map(|(l, (x, y))| format!("- {}  [{x},{y}]", one_line(l, 160))).collect();
            if ui.len() > MAX {
                linhas.push(format!("(… mais {} textos; role a tela para ver o resto)", ui.len() - MAX));
            }
            Ok(json!({ "texto": format!("Tela do Android ({w:.0}x{h:.0}). Textos na tela e onde tocar [x,y] (o que está mais abaixo aparece depois de rolar):\n{}", if linhas.is_empty() { "(nenhum texto)".into() } else { linhas.join("\n") }) }))
        }
        "console" => {
            on()?;
            let log = shell(SERIAL, "logcat -d -t 40 *:E")?;
            Ok(json!({ "texto": if log.trim().is_empty() { "Nenhum erro recente no Android.".to_string() } else { log } }))
        }
        "fechar" => {
            a.cards.lock().remove(card);
            if a.cards.lock().is_empty() {
                a.stop();
            }
            let _ = app.emit("portal-estado", json!({ "card": card, "device": "android", "aberto": false }));
            Ok(json!({ "texto": "Android desligado." }))
        }
        _ => Err(format!("ação desconhecida: {acao}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_lista_de_aparelhos() {
        let out = "List of devices attached\r\nR58N12ABC      device usb:1-1 product:a54xns model:SM_A546E device:a54x transport_id:2\r\nemulator-5554  device product:sdk_gphone64 model:sdk_gphone64_x86_64 transport_id:1\r\nXYZ  unauthorized usb:1-2 transport_id:3\r\n\r\n";
        let d = parse_devices(out);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0], Aparelho { serial: "R58N12ABC".into(), estado: "device".into(), modelo: "SM A546E".into(), emulador: false });
        assert!(d[1].emulador);
        assert_eq!(d[2].estado, "unauthorized");
        assert!(parse_devices("List of devices attached\n\n").is_empty());
        assert!(parse_devices("* daemon not running; starting now\n").is_empty());
    }

    #[test]
    fn le_tamanho_da_tela() {
        assert_eq!(parse_wm_size("Physical size: 1080x2340\n"), Some((1080, 2340)));
        // an override wins (the size apps see)
        assert_eq!(parse_wm_size("Physical size: 1080x2340\nOverride size: 720x1560\n"), Some((720, 1560)));
        assert_eq!(parse_wm_size("lixo"), None);
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        png.extend(720u32.to_be_bytes());
        png.extend(1520u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((720, 1520)));
        assert_eq!(png_size(b"nao"), None);
    }

    #[test]
    fn comandos_de_toque_texto_e_tecla() {
        assert_eq!(tap_args("R58", 100.4, 200.6), ["-s", "R58", "shell", "input", "tap", "100", "201"]);
        // spaces → %s, shell metacharacters escaped (adb shell runs it through sh), accents folded
        assert_eq!(text_args("R58", "olá mundo & cia"), ["-s", "R58", "shell", "input", "text", "ola%smundo%s\\&%scia"]);
        assert_eq!(text_args("R58", "ação 100%")[5], "acao%s100\\%");
        assert_eq!(key_args("R58", "voltar").unwrap(), ["-s", "R58", "shell", "input", "keyevent", "4"]);
        assert_eq!(key_args("R58", "inicio").unwrap()[5], "3");
        assert_eq!(key_args("R58", "Enter").unwrap()[5], "66");
        assert_eq!(key_args("R58", "Escape").unwrap()[5], "4");
        assert!(key_args("R58", "inexistente").is_none());
        assert_eq!(swipe_args("R58", 10.0, 500.0, 200.0, 180), ["-s", "R58", "shell", "input", "swipe", "10", "500", "10", "200", "180"]);
    }

    #[test]
    fn aspas_e_localhost() {
        assert_eq!(sh_quote("http://a.com/?x=1&y=2"), "'http://a.com/?x=1&y=2'");
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
        assert_eq!(local_port("http://localhost:3000/menu"), Some(3000));
        assert_eq!(local_port("http://127.0.0.1"), Some(80));
        assert_eq!(local_port("https://localhost/x"), Some(443));
        assert_eq!(local_port("https://google.com"), None);
        assert_eq!(local_port("http://localhost.evil.com:3000"), None);
    }

    #[test]
    fn config_do_aparelho() {
        let t = "hw.ramSize=1536\nhw.keyboard = no\nimage.sysdir.1=x\n";
        let t = set_ini(t, "hw.ramSize", "2048");
        let t = set_ini(&t, "hw.keyboard", "yes");
        let t = set_ini(&t, "hw.lcd.width", "720");
        assert_eq!(t, "hw.ramSize=2048\nhw.keyboard=yes\nimage.sysdir.1=x\nhw.lcd.width=720\n");
    }

    #[test]
    fn le_textos_da_tela() {
        let xml = r#"<?xml version='1.0'?><hierarchy><node index="0" text="" class="a" bounds="[0,0][720,1520]"><node index="1" text="Entrar &amp; jogar" content-desc="" bounds="[100,200][300,260]" /><node text="" content-desc="Menu" bounds="[0,0][80,80]" /><node text="" content-desc="" bounds="[1,1][2,2]" /></node></hierarchy>"#;
        let ui = parse_ui(xml);
        assert_eq!(ui, vec![("Entrar & jogar".to_string(), (200, 230)), ("Menu".to_string(), (40, 40))]);
    }

    #[test]
    fn so_o_que_esta_na_tela_e_sem_repetir() {
        let xml = r#"<node text="Entrar" bounds="[0,100][200,160]" /><node text="Entrar" bounds="[0,100][200,160]" /><node text="Rodape" bounds="[0,0][0,0]" /><node text="Sair" bounds="[0,1600][200,1600]" />"#;
        assert_eq!(parse_ui(xml), vec![("Entrar".to_string(), (100, 130))]);
    }

    #[test]
    fn abas_do_chrome() {
        let j = r#"[{"id":"A1","type":"page","url":"https://a"},{"id":"W","type":"service_worker"},{"id":"B2","type":"page","url":"https://b"}]"#;
        assert_eq!(page_ids(j), vec!["A1".to_string(), "B2".to_string()]);
        assert!(page_ids("lixo").is_empty());
    }

    #[test]
    fn desliga_sozinho_sem_uso() {
        let lim = Duration::from_secs(15 * 60);
        assert!(!idle_expired(1_000, 1_000 + 60, lim));
        assert!(!idle_expired(1_000, 1_000 + 899, lim));
        assert!(idle_expired(1_000, 1_000 + 900, lim));
        // clock going back never turns it off
        assert!(!idle_expired(5_000, 1_000, lim));
    }
}

#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore]
    fn status_neste_pc() {
        println!("{:#?}", status_now());
    }

    /// The real thing: boots the Ilha's emulator, opens a page, reads, taps, prints, stops.
    #[test]
    #[ignore]
    fn android_de_verdade() {
        let a = Arc::new(Android::default());
        // always turn it off (and save the quick-boot state), even when an assert fails
        struct Off(Arc<Android>);
        impl Drop for Off {
            fn drop(&mut self) {
                self.0.stop();
            }
        }
        let _off = Off(a.clone());
        let t0 = Instant::now();
        a.ensure(&|t| println!("{t}")).expect("ligar");
        println!("ligou em {:.0}s; tela {:?}", t0.elapsed().as_secs_f64(), a.size());
        // a tiny server on the PC, reached from the Android as localhost (adb reverse)
        let srv = std::net::TcpListener::bind("127.0.0.1:47899").unwrap();
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for s in srv.incoming().flatten() {
                let mut s = s;
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b);
                let body = "<meta name=viewport content='width=device-width'><h1>Ilha Android</h1><button style='font-size:30px' onclick=\"this.textContent='Clicou certo'\">Entrar</button>";
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let u = a.open_url("localhost:47899").expect("abrir");
        println!("abriu {u}");
        std::thread::sleep(Duration::from_secs(5));
        let ui = a.ui().expect("ler");
        println!("textos: {:?}", ui.iter().take(15).collect::<Vec<_>>());
        std::fs::write(std::env::temp_dir().join("ilha-android-1.png"), a.screencap().unwrap()).unwrap();
        let (_, (x, y)) = ui.iter().find(|(l, _)| l == "Entrar").expect("achou o botão Entrar").clone();
        Android::run(tap_args(SERIAL, x as f64, y as f64)).expect("tocar");
        std::thread::sleep(Duration::from_secs(2));
        let ui = a.ui().expect("ler de novo");
        assert!(ui.iter().any(|(l, _)| l == "Clicou certo"), "o toque não chegou: {ui:?}");
        println!("toque ok: o botão virou 'Clicou certo'");
        let png = a.screencap().expect("print");
        println!("print: {} bytes, {:?}", png.len(), png_size(&png));
        std::fs::write(std::env::temp_dir().join("ilha-android.png"), &png).unwrap();
        let ram = Command::new("powershell")
            .args(["-NoProfile", "-Command", "(Get-Process qemu-system-x86_64*,emulator* -ErrorAction SilentlyContinue | Measure-Object WorkingSet64 -Sum).Sum/1MB"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        println!("RAM do emulador: {ram} MB");
        a.stop();
        assert!(a.running().is_none());
    }
}
