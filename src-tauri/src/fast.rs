//! Low-latency stream for the mouse bridge on its own port (8778). tiny_http leaves Nagle's
//! algorithm on, which holds small writes until the previous one is acknowledged: tens of ms per
//! pointer move through the adb tunnel. Here every socket is TCP_NODELAY and every event is flushed.

use crate::{bus, diag};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use parking_lot::Mutex;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender, TrySendError};
use std::thread;
use std::time::Duration;

pub const PORT: u16 = 8778;
/// Open streams; the flag marks the panel page (the phone service only wants the pointer).
static SUBS: Mutex<Vec<(SyncSender<String>, bool)>> = Mutex::new(Vec::new());
/// Open streams of the phone's accessibility service (the mouse in the other apps).
static SERVICE: AtomicUsize = AtomicUsize::new(0);

/// The phone's mouse service has its stream open right now.
pub fn service_on() -> bool {
    SERVICE.load(Ordering::SeqCst) > 0
}

struct ServiceGuard;

impl Drop for ServiceGuard {
    fn drop(&mut self) {
        if SERVICE.fetch_sub(1, Ordering::SeqCst) == 1 {
            bus::send("mouse-servico", json!({ "conectado": false }), true);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum To {
    All,
    Panel,
    Service,
}

/// Sends one event to every open pointer stream.
pub fn send(json: &str) {
    deliver(json, To::All);
}

/// Sends one event only to the panel page (the audio visualizer).
pub fn send_panel(json: &str) {
    deliver(json, To::Panel);
}

/// Sends one event only to the phone's mouse service (pointer hide and screenshot flash).
pub fn send_service(json: &str) {
    deliver(json, To::Service);
}

fn deliver(json: &str, to: To) {
    let line = format!("data: {json}\n\n");
    SUBS.lock().retain(|(tx, panel)| {
        let skip = (to == To::Panel && !panel) || (to == To::Service && *panel);
        skip || !matches!(tx.try_send(line.clone()), Err(TrySendError::Disconnected(_) | TrySendError::Full(_)))
    });
}

fn serve(stream: TcpStream, key: &str) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    // Skip the rest of the request head.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    let mut w = stream;
    let target = first.split_whitespace().nth(1).unwrap_or("");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let param = |name: &str| query.split('&').find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='));
    let ok = path == "/ponteiro" && param("k") == Some(key);
    if !ok {
        return w.write_all(b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n");
    }
    w.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nConnection: keep-alive\r\n\r\nretry: 1000\n\n")?;
    w.flush()?;
    let service = param("de") == Some("mouse");
    let _guard = service.then(|| {
        SERVICE.fetch_add(1, Ordering::SeqCst);
        bus::send("mouse-servico", json!({ "conectado": true }), true);
        ServiceGuard
    });
    let (tx, rx) = sync_channel(256);
    SUBS.lock().push((tx, !service));
    loop {
        let chunk = match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(l) => l,
            Err(RecvTimeoutError::Timeout) => ": ping\n\n".into(),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        w.write_all(chunk.as_bytes())?;
        w.flush()?;
    }
}

pub fn spawn(key: String) {
    thread::spawn(move || {
        let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
            Ok(l) => l,
            Err(e) => return diag::log(&format!("canal do mouse nao abriu na porta {PORT}: {e}")),
        };
        for stream in listener.incoming().flatten() {
            let key = key.clone();
            thread::spawn(move || {
                let _ = serve(stream, &key);
            });
        }
    });
}
