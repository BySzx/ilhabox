//! Orquestra from the user's own phone ("Orquestra Remoto" app), from anywhere, over Tailscale.
//! Listens only on this PC's Tailscale address and only answers Tailscale peers. A phone pairs once
//! with a 6-digit code shown in the settings and then holds its own token; removing it in the
//! settings cuts it off.

use crate::pty::{PtyEvent, Ptys, Sink};
use crate::{agentes, bus, diag, hooks, pc};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, RecvTimeoutError, TrySendError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tiny_http::{Header, Method, Request, Response, Server};

/// The Ilha at home uses 47825: both apps may live on one PC.
pub const PORT: u16 = 47835;
const APP_NAME: &str = "IlhaBox";
pub const APK_URL: &str = "https://github.com/BySzx/ilhabox-releases/releases/download/orquestra-remoto/OrquestraRemoto.apk";
const CODE_TTL: Duration = Duration::from_secs(600);
const MAX_TRIES: u8 = 5;

#[derive(Serialize, Deserialize, Clone, Default)]
struct Aparelho {
    id: String,
    nome: String,
    token: String,
    criado: i64,
    visto: i64,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
struct Dados {
    ligado: bool,
    aparelhos: Vec<Aparelho>,
}

struct Listening {
    ip: IpAddr,
    server: Arc<Server>,
}

static APP: Mutex<Option<AppHandle>> = Mutex::new(None);
static DATA: Mutex<Option<Dados>> = Mutex::new(None);
static CODE: Mutex<Option<(String, Instant, u8)>> = Mutex::new(None);
static LISTEN: Mutex<Option<Listening>> = Mutex::new(None);
static TS: Mutex<Value> = Mutex::new(Value::Null);
static ERRO: Mutex<String> = Mutex::new(String::new());
static TICKING: Mutex<()> = Mutex::new(());

fn data_path() -> Option<PathBuf> {
    APP.lock().as_ref()?.path().app_config_dir().ok().map(|d| d.join("remoto.json"))
}

fn data() -> Dados {
    let path = data_path();
    let mut g = DATA.lock();
    if g.is_none() {
        *g = Some(path.and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    }
    g.clone().unwrap_or_default()
}

fn save(d: Dados) {
    if let Some(p) = data_path() {
        if let Ok(b) = serde_json::to_vec_pretty(&d) {
            let _ = std::fs::write(p, b);
        }
    }
    *DATA.lock() = Some(d);
}

fn pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into())
}

fn tailscale_exe() -> Option<PathBuf> {
    let pf = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));
    let p = pf.join("Tailscale").join("tailscale.exe");
    if p.is_file() {
        return Some(p);
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join("tailscale.exe")).find(|p| p.is_file()))
}

fn tailscale_status() -> Value {
    let Some(exe) = tailscale_exe() else { return json!({ "instalado": false }) };
    let mut c = std::process::Command::new(exe);
    c.args(["status", "--json"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = match c.output() {
        Ok(o) => o,
        Err(e) => return json!({ "instalado": true, "estado": "erro", "erro": e.to_string() }),
    };
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    let ip = v["Self"]["TailscaleIPs"].as_array().and_then(|l| l.iter().filter_map(Value::as_str).find(|s| s.parse::<std::net::Ipv4Addr>().is_ok())).unwrap_or_default();
    let nome = v["Self"]["DNSName"].as_str().unwrap_or_default().trim_end_matches('.');
    json!({ "instalado": true, "estado": v["BackendState"].as_str().unwrap_or("desconhecido"), "ip": ip, "nome": nome })
}

/// Tailscale addresses (100.64.0.0/10, fd7a:115c:a1e0::/48) and this PC itself.
pub fn tailnet_peer(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            (o[0] == 100 && (64..128).contains(&o[1])) || v.is_loopback()
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            (s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0) || v.is_loopback() || v.to_ipv4_mapped().is_some_and(|m| tailnet_peer(IpAddr::V4(m)))
        }
    }
}

pub fn status() -> Value {
    let d = data();
    let code = CODE.lock().as_ref().filter(|(_, t, _)| t.elapsed() < CODE_TTL).map(|(c, t, _)| json!({ "codigo": c, "restaS": CODE_TTL.saturating_sub(t.elapsed()).as_secs() }));
    let ouvindo = LISTEN.lock().as_ref().map(|l| format!("{}:{PORT}", l.ip));
    let aparelhos: Vec<Value> = d.aparelhos.iter().map(|a| json!({ "id": a.id, "nome": a.nome, "criado": a.criado, "visto": a.visto })).collect();
    json!({
        "ligado": d.ligado, "porta": PORT, "pc": pc_name(), "tailscale": TS.lock().clone(), "ouvindo": ouvindo,
        "erro": ERRO.lock().clone(), "codigo": code, "aparelhos": aparelhos, "apk": APK_URL,
    })
}

fn publish() {
    bus::send("remoto", status(), true);
}

pub fn set_on(on: bool) -> Result<Value, String> {
    let mut d = data();
    d.ligado = on;
    save(d);
    if !on {
        *CODE.lock() = None;
    }
    tick();
    Ok(status())
}

pub fn new_code() -> Result<Value, String> {
    if !data().ligado {
        return Err("Ligue o controle pelo celular primeiro.".into());
    }
    let c = format!("{:06}", rand::random::<u32>() % 1_000_000);
    *CODE.lock() = Some((c, Instant::now(), 0));
    publish();
    Ok(status())
}

pub fn remove(id: &str) -> Result<Value, String> {
    let mut d = data();
    let before = d.aparelhos.len();
    d.aparelhos.retain(|a| a.id != id);
    if d.aparelhos.len() == before {
        return Err("Esse aparelho não está mais na lista.".into());
    }
    save(d);
    diag::log("remoto: aparelho removido");
    publish();
    Ok(status())
}

pub fn spawn(app: AppHandle) {
    *APP.lock() = Some(app);
    let _ = thread::Builder::new().name("remoto".into()).spawn(|| loop {
        tick();
        thread::sleep(Duration::from_secs(30));
    });
}

/// Follows the Tailscale address: listens on it while the feature is on, stops when it goes away.
fn tick() {
    let _one = TICKING.lock();
    let on = data().ligado;
    let ts = if on { tailscale_status() } else { Value::Null };
    *TS.lock() = ts.clone();
    let want: Option<IpAddr> = if on { ts["ip"].as_str().and_then(|s| s.parse().ok()) } else { None };
    let current = LISTEN.lock().as_ref().map(|l| l.ip);
    if current != want || (on && want.is_none()) {
        if let Some(l) = LISTEN.lock().take() {
            l.server.unblock();
        }
        let erro = match want {
            Some(ip) => match Server::http((ip, PORT)) {
                Ok(s) => {
                    let s = Arc::new(s);
                    *LISTEN.lock() = Some(Listening { ip, server: s.clone() });
                    let _ = thread::Builder::new().name("remoto-http".into()).spawn(move || serve(s));
                    diag::log(&format!("remoto: ouvindo em {ip}:{PORT}"));
                    String::new()
                }
                Err(e) => format!("Não consegui abrir a porta {PORT} no endereço do Tailscale ({e})."),
            },
            None if !on => String::new(),
            None if ts["instalado"].as_bool() == Some(false) => "Instale o Tailscale neste PC e entre na sua conta.".into(),
            None if ts["estado"] != "Running" => format!("O Tailscale não está conectado ({}). Abra e conecte.", ts["estado"].as_str().unwrap_or("?")),
            None => "O Tailscale não informou o endereço deste PC.".into(),
        };
        *ERRO.lock() = erro;
    }
    publish();
}

/// tiny_http stops accepting on the first accept error (sleep, network change): forget the server
/// then, and the next tick (≤ 30 s) opens the port again.
fn serve(server: Arc<Server>) {
    for req in server.incoming_requests() {
        thread::spawn(move || handle(req));
    }
    let mut g = LISTEN.lock();
    if g.as_ref().is_some_and(|l| Arc::ptr_eq(&l.server, &server)) {
        *g = None;
    }
}

fn header(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).expect("header")
}

fn json_reply(req: Request, code: u16, body: &Value) {
    let r = Response::from_string(body.to_string())
        .with_status_code(code)
        .with_header(header("Content-Type", "application/json; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"));
    let _ = req.respond(r);
}

fn result_reply(req: Request, r: Result<Value, String>) {
    match r {
        Ok(v) => json_reply(req, 200, &json!({ "ok": true, "data": v })),
        Err(e) => json_reply(req, 400, &json!({ "ok": false, "erro": e })),
    }
}

fn query(url: &str, key: &str) -> Option<String> {
    url.split_once('?')?.1.split('&').find_map(|kv| kv.strip_prefix(&format!("{key}=")).map(str::to_string))
}

fn body(req: &mut Request) -> Value {
    let mut s = String::new();
    let _ = req.as_reader().take(64 * 1024).read_to_string(&mut s);
    serde_json::from_str(&s).unwrap_or(Value::Null)
}

fn asset(req: Request, path: &str) {
    let Some(app) = APP.lock().clone() else { return };
    match app.asset_resolver().get(path.to_string()) {
        Some(a) => {
            let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-store" };
            let r = Response::from_data(a.bytes().to_vec()).with_header(header("Content-Type", a.mime_type())).with_header(header("Cache-Control", cache));
            let _ = req.respond(r);
        }
        None => {
            let _ = req.respond(Response::from_string("não encontrado").with_status_code(404));
        }
    }
}

/// Index of the paired phone that sent this request (token in the header or `?t=`).
fn device(req: &Request, url: &str) -> Option<usize> {
    let bearer = req.headers().iter().find(|h| h.field.equiv("Authorization")).and_then(|h| h.value.as_str().strip_prefix("Bearer ").map(str::to_string));
    let t = bearer.or_else(|| query(url, "t"))?;
    if t.len() < 32 {
        return None;
    }
    data().aparelhos.iter().position(|a| a.token == t)
}

fn touch(i: usize) {
    let mut d = data();
    let now = pc::now_ms();
    if let Some(a) = d.aparelhos.get_mut(i) {
        if now - a.visto > 60_000 {
            a.visto = now;
            save(d);
            publish();
        }
    }
}

fn handle(mut req: Request) {
    if !req.remote_addr().is_some_and(|a| tailnet_peer(a.ip())) {
        let _ = req.respond(Response::empty(403));
        return;
    }
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let get = *req.method() == Method::Get;
    match path.as_str() {
        "/" | "/remoto.html" if get => return asset(req, "remoto.html"),
        p if get && p.starts_with("/assets/") && !p.contains("..") => return asset(req, &p[1..]),
        "/remoto/info" => return json_reply(req, 200, &json!({ "app": APP_NAME, "pc": pc_name(), "porta": PORT })),
        "/remoto/parear" if !get => return pair(req),
        _ => {}
    }
    let Some(dev) = device(&req, &url) else {
        return json_reply(req, 401, &json!({ "ok": false, "erro": "Este celular não está pareado com este PC." }));
    };
    touch(dev);
    match (get, path.as_str()) {
        (true, "/remoto/estado") => json_reply(req, 200, &estado()),
        (true, "/remoto/eventos") => events(req),
        (true, "/remoto/terminal") => terminal(req, &query(&url, "id").unwrap_or_default()),
        (true, "/remoto/conversa") => {
            let r = conversa(&query(&url, "id").unwrap_or_default(), query(&url, "v").as_deref());
            json_reply(req, 200, &r)
        }
        (false, "/remoto/tecla") => {
            let b = body(&mut req);
            let (id, dados) = (b["id"].as_str().unwrap_or_default(), b["dados"].as_str().unwrap_or_default());
            let r = if dados.is_empty() || dados.len() > 8192 {
                Err("Nada para enviar.".to_string())
            } else {
                with_app(|app| {
                    if dados.len() > 1 && dados.ends_with('\r') {
                        crate::mcp::digitar(app, id, dados.trim_end_matches('\r')).map(|_| Value::Null)
                    } else {
                        app.state::<Ptys>().write(id, dados.as_bytes()).map(|_| Value::Null)
                    }
                })
            };
            result_reply(req, r)
        }
        (false, "/remoto/mensagem") => {
            let b = body(&mut req);
            let r = agentes::message(b["id"].as_str().unwrap_or_default(), b["texto"].as_str().unwrap_or_default());
            if r.is_ok() {
                diag::log("remoto: mensagem enviada pelo celular");
            }
            result_reply(req, r)
        }
        (false, "/remoto/abrir") => result_reply(req, agentes::open_orquestra()),
        _ => json_reply(req, 404, &json!({ "ok": false, "erro": "rota desconhecida" })),
    }
}

fn with_app(f: impl FnOnce(&AppHandle) -> Result<Value, String>) -> Result<Value, String> {
    let app = APP.lock().clone().ok_or("O app ainda está abrindo.")?;
    f(&app)
}

/// Settles a pairing code. Wrong codes count; after a few the code is thrown away.
fn check_code(code: &str) -> bool {
    let mut g = CODE.lock();
    let verdict = match g.as_mut() {
        Some((c, t, tries)) if t.elapsed() < CODE_TTL => {
            if c == code {
                Some(true)
            } else {
                *tries += 1;
                (*tries < MAX_TRIES).then_some(false)
            }
        }
        _ => None,
    };
    match verdict {
        Some(true) => {
            *g = None;
            true
        }
        Some(false) => false,
        None => {
            *g = None;
            false
        }
    }
}

fn pair(mut req: Request) {
    let b = body(&mut req);
    let code: String = b["codigo"].as_str().unwrap_or_default().chars().filter(char::is_ascii_digit).collect();
    if !data().ligado || !check_code(&code) {
        return json_reply(req, 403, &json!({ "ok": false, "erro": "Código errado ou vencido. Gere outro nos Ajustes do PC." }));
    }
    let nome: String = b["aparelho"].as_str().unwrap_or("Celular").chars().filter(|c| !c.is_control()).take(60).collect();
    let token: String = (0..32).map(|_| format!("{:02x}", rand::random::<u8>())).collect();
    let now = pc::now_ms();
    let mut d = data();
    d.aparelhos.push(Aparelho { id: uuid::Uuid::new_v4().to_string(), nome: if nome.trim().is_empty() { "Celular".into() } else { nome }, token: token.clone(), criado: now, visto: now });
    save(d);
    diag::log("remoto: celular pareado");
    publish();
    json_reply(req, 200, &json!({ "ok": true, "token": token, "pc": pc_name(), "app": APP_NAME, "porta": PORT }));
}

fn fase(kind: &str, vivo: bool, saiu: bool, card_phase: Option<&str>) -> &'static str {
    if !vivo {
        return if saiu { "encerrado" } else { "parado" };
    }
    match card_phase {
        Some("esperando") => "esperando",
        Some("ocupado") => "trabalhando",
        Some("pronto") => "pronto",
        _ if kind == "claude" => "pronto",
        _ => "terminal",
    }
}

fn estado() -> Value {
    let Some(app) = APP.lock().clone() else { return json!({}) };
    let doc = crate::orq::orq_load(app.clone());
    let ptys = app.state::<Ptys>();
    let ags = agentes::list();
    let mut cartoes = Vec::new();
    for c in doc["cards"].as_array().into_iter().flatten() {
        let kind = c["kind"].as_str().unwrap_or_default();
        if !matches!(kind, "claude" | "cmd" | "powershell") {
            continue;
        }
        let id = c["id"].as_str().unwrap_or_default();
        let vivo = ptys.alive(id);
        let ag = ags.iter().filter(|a| a.cartao == id).max_by_key(|a| a.desde);
        cartoes.push(json!({
            "id": id, "nome": c["name"], "tipo": kind, "papel": c["role"],
            "fase": fase(kind, vivo, ptys.exit_code(id).is_some(), hooks::card_phase(id)),
            "detalhe": ag.map(|a| a.detalhe.clone()).unwrap_or_default(),
            "desde": ag.map(|a| a.desde), "fila": crate::mcp::queued(id), "vivo": vivo,
        }));
    }
    let fora: Vec<Value> = ags
        .iter()
        .filter(|a| a.cartao.is_empty())
        .map(|a| json!({ "sessao": a.sessao, "projeto": a.projeto, "fase": a.fase, "detalhe": a.detalhe, "desde": a.desde }))
        .collect();
    json!({
        "pc": pc_name(), "app": APP_NAME, "versao": app.package_info().version.to_string(),
        "orquestra": app.get_webview_window("orquestra").is_some(), "cartoes": cartoes, "fora": fora,
    })
}

/// The card's conversation from its Claude Code session file; `{igual: true}` when unchanged since `v`.
fn conversa(card: &str, v: Option<&str>) -> Value {
    let Some(app) = APP.lock().clone() else { return json!({ "achou": false }) };
    let doc = crate::orq::orq_load(app);
    let session = doc["cards"].as_array().and_then(|l| l.iter().find(|c| c["id"] == card)).and_then(|c| c["session"].as_str()).map(str::to_string);
    let Some(p) = crate::conversa::arquivo(card, session.as_deref()) else { return json!({ "achou": false }) };
    let versao = crate::conversa::versao(&p);
    if v == Some(versao.as_str()) {
        return json!({ "achou": true, "igual": true, "v": versao });
    }
    match crate::conversa::ler(&p) {
        Ok(itens) => json!({ "achou": true, "v": versao, "itens": itens }),
        Err(_) => json!({ "achou": false }),
    }
}

const SSE_HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nConnection: keep-alive\r\nX-Accel-Buffering: no\r\n\r\nretry: 3000\n\n";

fn send(w: &mut dyn Write, s: &str) -> bool {
    w.write_all(s.as_bytes()).and_then(|_| w.flush()).is_ok()
}

/// State of the cards (whenever it changes) and the "needs you" / "finished" alerts.
fn events(req: Request) {
    let rx = bus::subscribe();
    let mut w = req.into_writer();
    let mut last = estado().to_string();
    if !send(&mut *w, &format!("{SSE_HEAD}event: estado\ndata: {last}\n\n")) {
        return;
    }
    let (mut checked, mut quiet) = (Instant::now(), Instant::now());
    loop {
        let mut out = String::new();
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(frame) => {
                if let Some(rest) = frame.strip_prefix("event: agente-aviso\ndata: ") {
                    out.push_str("event: aviso\ndata: ");
                    out.push_str(rest);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if checked.elapsed() >= Duration::from_secs(1) || !out.is_empty() {
            checked = Instant::now();
            let now = estado().to_string();
            if now != last {
                out.push_str(&format!("event: estado\ndata: {now}\n\n"));
                last = now;
            }
        }
        if out.is_empty() && quiet.elapsed() >= Duration::from_secs(15) {
            out.push_str(": ping\n\n");
        }
        if !out.is_empty() {
            if !send(&mut *w, &out) {
                return;
            }
            quiet = Instant::now();
        }
    }
}

/// One card's terminal live: the recent output first, then every chunk (and size changes).
/// A phone too slow to keep up is dropped; it reconnects and starts again from the snapshot.
fn terminal(req: Request, id: &str) {
    let Some(app) = APP.lock().clone() else { return };
    let ptys = app.state::<Ptys>();
    let (tx, rx) = sync_channel::<PtyEvent>(4096);
    let overflow = Arc::new(AtomicBool::new(false));
    let of = overflow.clone();
    let sink: Sink = Box::new(move |e| {
        if let Err(TrySendError::Full(_)) = tx.try_send(e) {
            of.store(true, Ordering::SeqCst);
        }
    });
    let (tap, buf, mut size) = match ptys.tap(id, sink) {
        Ok(x) => x,
        Err(e) => return json_reply(req, 404, &json!({ "ok": false, "erro": e })),
    };
    let mut w = req.into_writer();
    let first = json!({ "b64": B64.encode(&buf), "cols": size.0, "rows": size.1, "vivo": ptys.alive(id) });
    let mut ok = send(&mut *w, &format!("{SSE_HEAD}event: inicio\ndata: {first}\n\n"));
    while ok && !overflow.load(Ordering::SeqCst) {
        let mut out = String::new();
        match rx.recv_timeout(Duration::from_secs(15)) {
            Ok(e) => {
                let (mut data, mut exit) = match e {
                    PtyEvent::Data(d) => (d, None),
                    PtyEvent::Exit(c) => (Vec::new(), Some(c)),
                };
                while exit.is_none() && data.len() < 64 * 1024 {
                    match rx.try_recv() {
                        Ok(PtyEvent::Data(d)) => data.extend(d),
                        Ok(PtyEvent::Exit(c)) => exit = Some(c),
                        Err(_) => break,
                    }
                }
                if !data.is_empty() {
                    out.push_str(&format!("event: dados\ndata: {}\n\n", json!({ "b64": B64.encode(&data) })));
                }
                if let Some(c) = exit {
                    out.push_str(&format!("event: fim\ndata: {}\n\n", json!({ "code": c })));
                }
            }
            Err(RecvTimeoutError::Timeout) => out.push_str(": ping\n\n"),
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if let Some(s) = ptys.size(id).filter(|s| *s != size) {
            size = s;
            out.push_str(&format!("event: tamanho\ndata: {}\n\n", json!({ "cols": s.0, "rows": s.1 })));
        }
        ok = send(&mut *w, &out);
    }
    ptys.untap(id, tap);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_aparelhos_do_tailscale() {
        let ok = |s: &str| tailnet_peer(s.parse().unwrap());
        assert!(ok("100.64.0.1"));
        assert!(ok("100.127.255.254"));
        assert!(ok("127.0.0.1"));
        assert!(ok("fd7a:115c:a1e0::1"));
        assert!(!ok("100.128.0.1"));
        assert!(!ok("100.63.0.1"));
        assert!(!ok("192.168.0.10"));
        assert!(!ok("10.0.0.5"));
        assert!(!ok("fd7a:115c:a1e1::1"));
    }

    #[test]
    fn fase_do_cartao() {
        assert_eq!(fase("claude", true, false, Some("ocupado")), "trabalhando");
        assert_eq!(fase("claude", true, false, Some("esperando")), "esperando");
        assert_eq!(fase("claude", true, false, None), "pronto");
        assert_eq!(fase("cmd", true, false, None), "terminal");
        assert_eq!(fase("claude", false, true, Some("ocupado")), "encerrado");
        assert_eq!(fase("claude", false, false, None), "parado");
    }

    #[test]
    fn codigo_de_pareamento() {
        *CODE.lock() = Some(("123456".into(), Instant::now(), 0));
        assert!(!check_code("000000"));
        assert!(check_code("123456"));
        assert!(!check_code("123456"), "o código vale uma vez só");
        *CODE.lock() = Some(("654321".into(), Instant::now(), 0));
        for _ in 0..MAX_TRIES {
            assert!(!check_code("111111"));
        }
        assert!(!check_code("654321"), "errou demais: o código foi descartado");
    }
}
