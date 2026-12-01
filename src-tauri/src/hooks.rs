//! Claude Code integration: HTTP hooks POST each event to this local server.

use serde_json::{json, Value};
use std::io::Read;
use std::{fs, path::PathBuf, thread};
use tauri::{AppHandle, Emitter};

/// Own ports (the Ilha at home uses 47823/47824): both apps may live on one PC.
pub const PORT: u16 = 47833;

/// Last known state per Claude session: "ocupado" | "esperando" | "pronto" (used by the Orquestra outbox).
static PHASES: parking_lot::Mutex<Option<std::collections::HashMap<String, &'static str>>> = parking_lot::Mutex::new(None);

pub fn phase(session: &str) -> Option<&'static str> {
    PHASES.lock().as_ref().and_then(|m| m.get(session).copied())
}

pub fn set_phase(session: &str, p: &'static str) {
    PHASES.lock().get_or_insert_with(Default::default).insert(session.to_string(), p);
    SINCE.lock().get_or_insert_with(Default::default).insert(format!("sess:{session}"), std::time::Instant::now());
}

pub fn forget(session: &str) {
    if let Some(m) = PHASES.lock().as_mut() {
        m.remove(session);
    }
}

/// Same phases, per Orquestra card. Every hook carries the card's `ILHA_ORQ_URL` in a header, so a
/// Claude typed by hand inside a CMD/PowerShell card is known too (it has no session id on the card).
static CARD_PHASES: parking_lot::Mutex<Option<std::collections::HashMap<String, &'static str>>> = parking_lot::Mutex::new(None);

pub fn card_phase(card: &str) -> Option<&'static str> {
    CARD_PHASES.lock().as_ref().and_then(|m| m.get(card).copied())
}

pub fn set_card_phase(card: &str, p: &'static str) {
    CARD_PHASES.lock().get_or_insert_with(Default::default).insert(card.to_string(), p);
    SINCE.lock().get_or_insert_with(Default::default).insert(format!("card:{card}"), std::time::Instant::now());
}

/// When each card/session entered its current phase (to spot an "ocupado" that never ended: Esc, crash).
static SINCE: parking_lot::Mutex<Option<std::collections::HashMap<String, std::time::Instant>>> = parking_lot::Mutex::new(None);

/// How long the card (or else its session) has been in its current phase.
pub fn phase_age(card: &str, session: Option<&str>) -> Option<std::time::Duration> {
    let g = SINCE.lock();
    let m = g.as_ref()?;
    m.get(&format!("card:{card}")).or_else(|| session.and_then(|s| m.get(&format!("sess:{s}")))).map(|t| t.elapsed())
}

pub fn forget_card(card: &str) {
    if let Some(m) = CARD_PHASES.lock().as_mut() {
        m.remove(card);
    }
}

/// Header with the card's Orquestra address (`$ILHA_ORQ_URL`, expanded by Claude Code).
pub const CARD_HEADER: &str = "X-Ilha-Orq";

/// None = ignore the event; Some(None) = forget the session; Some(Some(p)) = new phase.
fn phase_for(v: &Value) -> Option<Option<&'static str>> {
    Some(Some(match v["hook_event_name"].as_str().unwrap_or_default() {
        "Stop" => "pronto",
        "SessionEnd" => return Some(None),
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => "ocupado",
        "Notification" => {
            // the idle reminder (~60 s after Stop) is not a dialog: keep "pronto"
            let idle = v["notification_type"] == "idle_prompt" || v["message"].as_str().is_some_and(|m| m.contains("waiting for your input"));
            if idle {
                return None;
            }
            "esperando"
        }
        _ => return None,
    }))
}

/// `card` is the verified card id from the header (None outside a card).
/// Returns the card and the prompt text when that card has just stopped on an approval prompt.
fn track(v: &Value, card: Option<&str>) -> Option<(String, String)> {
    let sid = v["session_id"].as_str()?;
    let mut waiting = None;
    match phase_for(v) {
        Some(Some(p)) => {
            set_phase(sid, p);
            if let Some(c) = card {
                if p == "esperando" && card_phase(c) != Some("esperando") {
                    waiting = Some((c.to_string(), v["message"].as_str().unwrap_or("pedido de aprovação").to_string()));
                }
                set_card_phase(c, p);
            }
        }
        Some(None) => {
            forget(sid);
            if let Some(c) = card {
                forget_card(c);
            }
        }
        None => {}
    }
    waiting
}
const EVENTS: [&str; 7] = ["UserPromptSubmit", "PreToolUse", "PostToolUse", "Notification", "Stop", "SubagentStop", "SessionEnd"];
const MAX_BODY: u64 = 2 * 1024 * 1024;

fn url() -> String {
    format!("http://127.0.0.1:{PORT}/hook")
}

pub fn spawn(app: AppHandle) {
    thread::Builder::new()
        .name("claude-hooks".into())
        .spawn(move || {
            let Ok(server) = tiny_http::Server::http(("127.0.0.1", PORT)) else { return };
            let json_hdr = tiny_http::Header::from_bytes("Content-Type", "application/json").expect("header");
            for mut req in server.incoming_requests() {
                // browsers always send Origin; Claude Code's HTTP hooks don't → a web page can't fake events
                if req.headers().iter().any(|h| h.field.equiv("Origin")) {
                    let _ = req.respond(tiny_http::Response::empty(403));
                    continue;
                }
                if req.method() == &tiny_http::Method::Post && req.url().starts_with("/hook") {
                    let card = req
                        .headers()
                        .iter()
                        .find(|h| h.field.equiv(CARD_HEADER))
                        .and_then(|h| crate::mcp::card_of_url(h.value.as_str()));
                    let mut body = String::new();
                    let _ = req.as_reader().take(MAX_BODY).read_to_string(&mut body);
                    if let Ok(v) = serde_json::from_str::<Value>(&body) {
                        if let Some((c, m)) = track(&v, card.as_deref()) {
                            crate::mcp::card_waiting(&app, &c, &m);
                        }
                        crate::agentes::on_hook(&v, card.as_deref());
                        let _ = app.emit("claude", slim(v));
                    }
                }
                let _ = req.respond(tiny_http::Response::from_string("{}").with_header(json_hdr.clone()));
            }
        })
        .expect("hooks thread");
}

/// Only forward what the UI renders; tool outputs can be huge.
fn slim(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        o.remove("tool_response");
        o.remove("transcript_path");
        if let Some(Value::String(p)) = o.get_mut("prompt") {
            p.truncate(p.char_indices().nth(400).map(|(i, _)| i).unwrap_or(p.len()));
        }
    }
    v
}

fn settings_path() -> Result<PathBuf, String> {
    dirs::home_dir().map(|h| h.join(".claude").join("settings.json")).ok_or_else(|| "home não encontrada".into())
}

fn ours(entry: &Value) -> bool {
    entry["hooks"].as_array().is_some_and(|hs| hs.iter().any(|h| h["url"].as_str() == Some(&url())))
}

/// Our hook entry: each event also says which Orquestra card it came from (empty outside the Ilha).
fn entry() -> Value {
    json!({ "hooks": [{
        "type": "http", "url": url(), "timeout": 2,
        "headers": { CARD_HEADER: "$ILHA_ORQ_URL" }, "allowedEnvVars": ["ILHA_ORQ_URL"]
    }] })
}

/// Ours and already in the current shape (older installs lack the card header).
fn current(entry: &Value) -> bool {
    ours(entry) && entry["hooks"].as_array().is_some_and(|hs| hs.iter().any(|h| h["headers"][CARD_HEADER].is_string()))
}

fn read_settings(path: &PathBuf) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => serde_json::from_str(&s).map_err(|e| format!("settings.json inválido: {e}")),
        _ => Ok(json!({})),
    }
}

fn write_settings(path: &PathBuf, v: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if path.exists() {
        let _ = fs::copy(path, path.with_extension("json.ilha-backup"));
    }
    fs::write(path, serde_json::to_string_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

pub fn install() -> Result<String, String> {
    let path = settings_path()?;
    let mut root = read_settings(&path)?;
    if !root.is_object() {
        return Err("settings.json não é um objeto".into());
    }
    let hooks = root.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("campo hooks inválido")?;
    for ev in EVENTS {
        let list = hooks.entry(ev).or_insert_with(|| json!([]));
        let arr = list.as_array_mut().ok_or("lista de hooks inválida")?;
        if !arr.iter().any(current) {
            arr.retain(|e| !ours(e)); // upgrade an older entry in place
            arr.push(entry());
        }
    }
    write_settings(&path, &root)?;
    Ok(path.display().to_string())
}

pub fn uninstall() -> Result<(), String> {
    let path = settings_path()?;
    let mut root = read_settings(&path)?;
    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        for ev in EVENTS {
            if let Some(arr) = hooks.get_mut(ev).and_then(Value::as_array_mut) {
                arr.retain(|e| !ours(e));
            }
        }
        hooks.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()));
    }
    write_settings(&path, &root)
}

pub fn installed() -> bool {
    settings_path()
        .and_then(|p| read_settings(&p))
        // every event must be ours, so new events (e.g. SessionEnd) prompt a re-install
        .map(|root| EVENTS.iter().all(|ev| root["hooks"][ev].as_array().is_some_and(|a| a.iter().any(current))))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fase_dos_eventos() {
        assert_eq!(phase_for(&json!({ "hook_event_name": "Stop" })), Some(Some("pronto")));
        assert_eq!(phase_for(&json!({ "hook_event_name": "PreToolUse" })), Some(Some("ocupado")));
        assert_eq!(phase_for(&json!({ "hook_event_name": "Notification", "notification_type": "permission_prompt", "message": "Claude needs your permission" })), Some(Some("esperando")));
        // idle reminder ~60 s after Stop must not block the outbox
        assert_eq!(phase_for(&json!({ "hook_event_name": "Notification", "message": "Claude is waiting for your input" })), None);
        assert_eq!(phase_for(&json!({ "hook_event_name": "Notification", "notification_type": "idle_prompt", "message": "x" })), None);
        // session over: forget it
        assert_eq!(phase_for(&json!({ "hook_event_name": "SessionEnd" })), Some(None));
    }

    #[test]
    fn fase_por_cartao() {
        track(&json!({ "hook_event_name": "Stop", "session_id": "s-c1" }), Some("cartao-1"));
        assert_eq!(card_phase("cartao-1"), Some("pronto"));
        track(&json!({ "hook_event_name": "PreToolUse", "session_id": "s-c1" }), Some("cartao-1"));
        assert_eq!(card_phase("cartao-1"), Some("ocupado"));
        track(&json!({ "hook_event_name": "SessionEnd", "session_id": "s-c1" }), Some("cartao-1"));
        assert_eq!(card_phase("cartao-1"), None);
        // outside a card only the session is tracked
        track(&json!({ "hook_event_name": "Stop", "session_id": "s-fora" }), None);
        assert_eq!(phase("s-fora"), Some("pronto"));
    }

    #[test]
    fn aviso_de_aprovacao_so_na_entrada() {
        let perm = json!({ "hook_event_name": "Notification", "notification_type": "permission_prompt", "message": "Claude needs your permission to use roblox-studio", "session_id": "s-w" });
        track(&json!({ "hook_event_name": "PreToolUse", "session_id": "s-w" }), Some("cartao-w"));
        let r = track(&perm, Some("cartao-w"));
        assert_eq!(r, Some(("cartao-w".to_string(), "Claude needs your permission to use roblox-studio".to_string())));
        // the same prompt notified again: no second warning
        assert_eq!(track(&perm, Some("cartao-w")), None);
        // after working again, a new prompt warns again
        track(&json!({ "hook_event_name": "PostToolUse", "session_id": "s-w" }), Some("cartao-w"));
        assert!(track(&perm, Some("cartao-w")).is_some());
        // outside a card: nobody to warn
        assert_eq!(track(&perm, None), None);
    }

    #[test]
    fn entrada_leva_o_cracha() {
        let e = entry();
        assert!(ours(&e) && current(&e));
        assert_eq!(e["hooks"][0]["headers"][CARD_HEADER], "$ILHA_ORQ_URL");
        assert_eq!(e["hooks"][0]["allowedEnvVars"][0], "ILHA_ORQ_URL");
        // the old shape is ours but must be upgraded
        let velha = json!({ "hooks": [{ "type": "http", "url": url(), "timeout": 2 }] });
        assert!(ours(&velha) && !current(&velha));
    }

    #[test]
    fn esquece_sessao() {
        set_phase("s-teste", "pronto");
        forget("s-teste");
        assert_eq!(phase("s-teste"), None);
    }
}
