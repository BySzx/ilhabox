//! A card's conversation for the phone, read from Claude Code's own session file (JSONL): what the
//! user said, what Claude answered and each tool step, without the terminal's frames and spinners.

use serde_json::{json, Value};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// Only the end of a long session is read.
const TAIL: u64 = 768 * 1024;
const MAX_ITENS: usize = 160;

/// The card's session file: the one the hooks reported, else `<session>.jsonl` under ~/.claude/projects.
pub fn arquivo(card: &str, session: Option<&str>) -> Option<PathBuf> {
    if let Some(p) = crate::agentes::transcript_of(card).map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let s = session?;
    let root = dirs::home_dir()?.join(".claude").join("projects");
    std::fs::read_dir(root).ok()?.flatten().map(|d| d.path().join(format!("{s}.jsonl"))).find(|p| p.is_file())
}

/// Size and modification time: the phone asks again only when this changes.
pub fn versao(p: &Path) -> String {
    let m = std::fs::metadata(p).ok();
    let len = m.as_ref().map(|m| m.len()).unwrap_or(0);
    let t = m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis()).unwrap_or(0);
    format!("{len}-{t}")
}

pub fn ler(p: &Path) -> std::io::Result<Vec<Value>> {
    let mut f = File::open(p)?;
    let len = f.metadata()?.len();
    let start = len.saturating_sub(TAIL);
    f.seek(SeekFrom::Start(start))?;
    let mut b = Vec::new();
    f.read_to_end(&mut b)?;
    let tudo = String::from_utf8_lossy(&b);
    let s: &str = &tudo;
    let s = if start > 0 { s.split_once('\n').map(|x| x.1).unwrap_or_default() } else { s };
    Ok(itens(s, MAX_ITENS))
}

fn eh_teste(cmd: &str) -> bool {
    let l = cmd.to_lowercase();
    l.contains("cargo check") || l.split(|c: char| !c.is_alphanumeric()).any(|t| matches!(t, "test" | "tests" | "vitest" | "jest" | "pytest" | "clippy" | "tsc" | "eslint" | "lint"))
}

fn primeira_linha(s: &str, n: usize) -> String {
    let l = s.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
    if l.chars().count() > n {
        l.chars().take(n - 1).collect::<String>() + "…"
    } else {
        l.to_string()
    }
}

fn passo(b: &Value, ts: &str) -> Value {
    let i = &b["input"];
    let nome_arq = |k: &str| i[k].as_str().map(|p| p.rsplit(['\\', '/']).next().unwrap_or(p).to_string());
    let campo = |k: &str| i[k].as_str().map(|x| primeira_linha(x, 90));
    let (tipo, verbo, alvo) = match b["name"].as_str().unwrap_or_default() {
        "Read" | "NotebookRead" => ("ler", "Leu", nome_arq("file_path").or_else(|| nome_arq("notebook_path"))),
        "Grep" => ("ler", "Buscou", campo("pattern")),
        "Glob" | "LS" => ("ler", "Procurou", campo("pattern").or_else(|| campo("path"))),
        "Edit" | "MultiEdit" | "NotebookEdit" => ("editar", "Editou", nome_arq("file_path").or_else(|| nome_arq("notebook_path"))),
        "Write" => ("editar", "Criou", nome_arq("file_path")),
        "Bash" | "PowerShell" => {
            let c = campo("command");
            if c.as_deref().is_some_and(eh_teste) {
                ("testar", "Testou", c)
            } else {
                ("rodar", "Rodou", c)
            }
        }
        "WebFetch" => ("web", "Abriu", campo("url")),
        "WebSearch" => ("web", "Pesquisou", campo("query")),
        "Task" | "Agent" => ("agente", "Chamou um ajudante", campo("description")),
        "TodoWrite" => ("outro", "Atualizou a lista de tarefas", None),
        n if n.starts_with("mcp__") => ("outro", "Usou", Some(n.rsplit("__").next().unwrap_or(n).replace('_', " "))),
        n => ("outro", "Usou", Some(n.to_string())),
    };
    json!({ "t": "passo", "tipo": tipo, "verbo": verbo, "alvo": alvo.unwrap_or_default(), "ts": ts })
}

/// What the user typed, without Claude Code's own wrappers (reminders, local commands).
fn limpar_usuario(s: &str) -> String {
    let t = s.trim();
    if t.starts_with("<command-") || t.starts_with("<local-command") || t.starts_with("Caveat:") {
        return String::new();
    }
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("<system-reminder>") {
        out.push_str(&rest[..i]);
        rest = rest[i..].find("</system-reminder>").map(|j| &rest[i + j + "</system-reminder>".len()..]).unwrap_or("");
    }
    out.push_str(rest);
    let out = out.trim();
    if out.starts_with("[Request interrupted by user") {
        return "(interrompido)".into();
    }
    out.to_string()
}

/// Session lines → conversation items (oldest first, at most `max`).
pub fn itens(jsonl: &str, max: usize) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for line in jsonl.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["isSidechain"].as_bool() == Some(true) || v["isMeta"].as_bool() == Some(true) {
            continue;
        }
        let ts = v["timestamp"].as_str().unwrap_or_default();
        match v["type"].as_str() {
            Some("user") => {
                let c = &v["message"]["content"];
                let texto = match c.as_str() {
                    Some(s) => s.to_string(),
                    None => c.as_array().into_iter().flatten().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
                };
                let t = limpar_usuario(&texto);
                if !t.is_empty() {
                    out.push(json!({ "t": "voce", "texto": t, "ts": ts }));
                }
            }
            Some("assistant") => {
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    match b["type"].as_str() {
                        Some("text") => {
                            let t = b["text"].as_str().unwrap_or_default().trim();
                            let repetido = out.last().is_some_and(|l| l["t"] == "claude" && l["texto"] == t);
                            if !t.is_empty() && !repetido {
                                out.push(json!({ "t": "claude", "texto": t, "ts": ts }));
                            }
                        }
                        Some("tool_use") => out.push(passo(b, ts)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let n = out.len();
    out.drain(..n.saturating_sub(max));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversa_da_sessao() {
        let jsonl = [
            r#"{"type":"summary","summary":"x"}"#,
            r#"{"type":"user","isMeta":true,"message":{"role":"user","content":"Caveat: ..."}}"#,
            r#"{"type":"user","message":{"role":"user","content":"<command-name>/clear</command-name>"}}"#,
            r#"{"type":"user","timestamp":"2026-12-24T18:43:00Z","message":{"role":"user","content":"me avisa quando o video ficar pronto<system-reminder>ignore</system-reminder>"}}"#,
            r#"{"type":"assistant","timestamp":"t2","message":{"content":[{"type":"thinking","thinking":"hm"},{"type":"tool_use","name":"Read","input":{"file_path":"C:\\proj\\cena_corredor.ts"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"a","content":"..."}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"npm run test -- relatorios\nmais"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ffmpeg -i a.mp4"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__roblox_studio__run_code","input":{}}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"subagente"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"  Pronto, testei.  "}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Pronto, testei."}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            "linha quebrada {",
        ]
        .join("\n");
        let it = itens(&jsonl, 50);
        let t: Vec<String> = it.iter().map(|i| format!("{}|{}|{}", i["t"].as_str().unwrap(), i["verbo"].as_str().unwrap_or(""), i["texto"].as_str().or(i["alvo"].as_str()).unwrap_or(""))).collect();
        assert_eq!(
            t,
            [
                "voce||me avisa quando o video ficar pronto",
                "passo|Leu|cena_corredor.ts",
                "passo|Testou|npm run test -- relatorios",
                "passo|Rodou|ffmpeg -i a.mp4",
                "passo|Usou|run code",
                "claude||Pronto, testei.",
                "voce||(interrompido)",
            ]
        );
        assert_eq!(it[0]["ts"], "2026-12-24T18:43:00Z");
        assert_eq!(itens(&jsonl, 2).len(), 2);
    }
}
