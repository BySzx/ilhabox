//! Every Claude Code on this PC, summed up for the phone: who is working, who is waiting for the
//! user, and a pop-up when one finishes or needs a hand. Fed by the Claude Code hooks.

use crate::{bus, pc};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::{AppHandle, Manager};

#[derive(Clone, Serialize)]
pub struct Agente {
    pub sessao: String,
    /// Orquestra card (empty for a Claude outside the canvas).
    pub cartao: String,
    pub nome: String,
    pub projeto: String,
    /// "trabalhando" | "esperando" | "pronto"
    pub fase: String,
    pub desde: i64,
    /// What it asked for when waiting, or the last prompt it got.
    pub detalhe: String,
    pub inicio_tarefa: i64,
    /// Claude Code's session file (`transcript_path`), for the conversation on the phone.
    #[serde(skip)]
    pub transcript: String,
}

static APP: Mutex<Option<AppHandle>> = Mutex::new(None);
static LIST: Mutex<Option<HashMap<String, Agente>>> = Mutex::new(None);
/// Finishing a task this short is not worth a pop-up.
const MIN_TASK_MS: i64 = 20_000;
/// A Claude idle this long leaves the list.
const IDLE_GONE_MS: i64 = 3 * 3_600_000;

pub fn init(app: AppHandle) {
    *APP.lock() = Some(app);
    publish();
}

fn card_name(card: &str) -> Option<String> {
    let app = APP.lock().clone()?;
    let doc = crate::orq::orq_load(app);
    doc["cards"].as_array()?.iter().find(|c| c["id"] == card)?["name"].as_str().map(str::to_string)
}

fn short(s: &str, n: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > n {
        s.chars().take(n - 1).collect::<String>() + "…"
    } else {
        s
    }
}

pub fn on_hook(v: &Value, card: Option<&str>) {
    let Some(sid) = v["session_id"].as_str() else { return };
    let ev = v["hook_event_name"].as_str().unwrap_or_default();
    let now = pc::now_ms();
    let mut alert = None;
    {
        let mut g = LIST.lock();
        let list = g.get_or_insert_with(HashMap::new);
        if ev == "SessionEnd" {
            list.remove(sid);
        } else {
            let projeto = v["cwd"].as_str().and_then(|c| c.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next()).unwrap_or_default().to_string();
            let a = list.entry(sid.to_string()).or_insert_with(|| Agente {
                sessao: sid.to_string(),
                cartao: String::new(),
                nome: String::new(),
                projeto: projeto.clone(),
                fase: "pronto".into(),
                desde: now,
                detalhe: String::new(),
                inicio_tarefa: now,
                transcript: String::new(),
            });
            if let Some(t) = v["transcript_path"].as_str() {
                a.transcript = t.to_string();
            }
            if let Some(c) = card {
                a.cartao = c.to_string();
            }
            if !projeto.is_empty() {
                a.projeto = projeto;
            }
            let fase = match ev {
                "UserPromptSubmit" => {
                    a.detalhe = short(v["prompt"].as_str().unwrap_or_default(), 140);
                    a.inicio_tarefa = now;
                    Some("trabalhando")
                }
                "PreToolUse" | "PostToolUse" => Some("trabalhando"),
                "Stop" => Some("pronto"),
                "Notification" => {
                    let msg = v["message"].as_str().unwrap_or_default();
                    let idle = v["notification_type"] == "idle_prompt" || msg.contains("waiting for your input");
                    (!idle).then(|| {
                        a.detalhe = short(msg, 140);
                        "esperando"
                    })
                }
                _ => None,
            };
            if let Some(f) = fase {
                if a.fase != f {
                    if f == "esperando" {
                        alert = Some(("esperando", a.clone()));
                    } else if f == "pronto" && a.fase == "trabalhando" && now - a.inicio_tarefa >= MIN_TASK_MS {
                        alert = Some(("terminou", a.clone()));
                    }
                    a.fase = f.into();
                    a.desde = now;
                }
            }
        }
        list.retain(|_, a| a.fase != "pronto" || now - a.desde < IDLE_GONE_MS);
    }
    if let Some((tipo, mut a)) = alert {
        if !a.cartao.is_empty() {
            a.nome = card_name(&a.cartao).unwrap_or_default();
        }
        let quem = if a.nome.is_empty() { if a.projeto.is_empty() { "Claude".to_string() } else { format!("Claude · {}", a.projeto) } } else { a.nome.clone() };
        let texto = if tipo == "esperando" {
            if a.detalhe.is_empty() { "Precisa de você".to_string() } else { a.detalhe.clone() }
        } else {
            format!("Terminou em {} min", ((now - a.inicio_tarefa) as f64 / 60_000.0).round().max(1.0))
        };
        bus::send("agente-aviso", json!({ "tipo": tipo, "quem": quem, "texto": texto, "sessao": a.sessao, "cartao": a.cartao, "ts": now }), false);
    }
    publish();
}

/// Session file of the latest Claude seen in this card.
pub fn transcript_of(card: &str) -> Option<String> {
    LIST.lock().as_ref()?.values().filter(|a| a.cartao == card && !a.transcript.is_empty()).max_by_key(|a| a.desde).map(|a| a.transcript.clone())
}

/// Every Claude this PC knows about, with the card names filled in.
pub fn list() -> Vec<Agente> {
    let mut list: Vec<Agente> = LIST.lock().as_ref().map(|m| m.values().cloned().collect()).unwrap_or_default();
    for a in &mut list {
        if !a.cartao.is_empty() {
            a.nome = card_name(&a.cartao).unwrap_or_default();
        }
    }
    list
}

fn publish() {
    let mut list = list();
    let rank = |f: &str| match f {
        "esperando" => 0,
        "trabalhando" => 1,
        _ => 2,
    };
    list.sort_by(|a, b| rank(&a.fase).cmp(&rank(&b.fase)).then(b.desde.cmp(&a.desde)));
    bus::send("agentes", json!({ "lista": list, "hooks": crate::hooks::installed(), "orquestra": APP.lock().as_ref().is_some_and(|a| a.get_webview_window("orquestra").is_some()) }), true);
}

/// A message typed on the phone, queued into an Orquestra card like any agent message.
pub fn message(card: &str, text: &str) -> Result<Value, String> {
    let app = APP.lock().clone().ok_or("A IlhaBox ainda está abrindo.")?;
    let text = short(text, 2000);
    if text.is_empty() {
        return Err("A mensagem está vazia.".into());
    }
    crate::mcp::from_user(&app, card, &text)?;
    Ok(json!({ "ok": true }))
}

pub fn open_orquestra() -> Result<Value, String> {
    let app = APP.lock().clone().ok_or("A IlhaBox ainda está abrindo.")?;
    tauri::async_runtime::spawn(async move {
        let _ = crate::orq::orquestra_open(app).await;
        publish();
    });
    Ok(json!({ "ok": true }))
}
