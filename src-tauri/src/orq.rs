//! Orquestra: full-screen canvas window, terminal commands and layout persistence.

use crate::pty::{PtyEvent, Ptys};
use base64::Engine;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

fn empty_doc() -> Value {
    json!({ "cards": [], "links": [], "view": { "x": 0, "y": 0, "z": 1 } })
}

pub fn load_doc(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(|v| v.is_object())
        .unwrap_or_else(empty_doc)
}

pub fn save_doc(path: &Path, v: &Value) -> Result<(), String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn doc_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map(|d| d.join("orquestra.json")).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn orq_load(app: AppHandle) -> Value {
    doc_path(&app).map(|p| load_doc(&p)).unwrap_or_else(|_| empty_doc())
}

#[tauri::command]
pub fn orq_save(app: AppHandle, doc: Value) -> Result<(), String> {
    save_doc(&doc_path(&app)?, &doc)
}

/// Async: building a window inside a sync command deadlocks on Windows.
#[tauri::command]
pub async fn orquestra_open(app: AppHandle) -> Result<(), String> {
    open_big(&app, "orquestra", "IlhaBox · Orquestra")
}

/// Opens (or brings back) a big window, maximized on the monitor it lands on.
/// `.maximized(true)` on the builder is ignored for hidden-then-shown webviews, so maximize after building.
fn open_big(app: &AppHandle, label: &str, title: &str) -> Result<(), String> {
    let w = match app.get_webview_window(label) {
        Some(w) => w,
        None => WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("{label}.html").into()))
            .title(title)
            .inner_size(1400.0, 860.0)
            .min_inner_size(900.0, 560.0)
            .decorations(true)
            .visible(false)
            .background_color(tauri::window::Color(14, 14, 18, 255))
            .build()
            .map_err(|e| e.to_string())?,
    };
    let _ = w.unminimize();
    let _ = w.maximize();
    let _ = w.show();
    w.set_focus().map_err(|e| e.to_string())
}

/// The Claude Code hooks (status and messaging need them); `install` adds them to ~/.claude/settings.json.
#[tauri::command]
pub fn orq_hooks(install: bool) -> Result<Value, String> {
    if install {
        crate::hooks::install()?;
    }
    Ok(json!({ "hooks": crate::hooks::installed() }))
}

/// F11 in the big windows: real full screen (covers the taskbar) on/off.
#[tauri::command]
pub fn win_fullscreen(window: tauri::WebviewWindow) -> Result<bool, String> {
    let on = !window.is_fullscreen().map_err(|e| e.to_string())?;
    window.set_fullscreen(on).map_err(|e| e.to_string())?;
    Ok(on)
}

/// Finds `name` in `dirs` the way a user expects on Windows: `.exe` first, then npm-style `.cmd`/`.bat`
/// shims (run through `cmd.exe /c`). Extension-less files (sh scripts from npm) are skipped.
pub fn pick(name: &str, dirs: &[PathBuf]) -> Option<(String, Vec<String>)> {
    for d in dirs {
        let exe = d.join(format!("{name}.exe"));
        if exe.is_file() {
            return Some((exe.display().to_string(), vec![]));
        }
    }
    for d in dirs {
        for ext in ["cmd", "bat"] {
            let f = d.join(format!("{name}.{ext}"));
            if f.is_file() {
                return Some(("cmd.exe".into(), vec!["/c".into(), f.display().to_string()]));
            }
        }
    }
    None
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default()
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36 && s.chars().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// Program + args for each card kind.
pub const MODELS: [&str; 4] = ["opus", "sonnet", "haiku", "fable"];
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Model alias or a full `claude-…` id (letters, digits, dot, dash only).
pub fn valid_model(m: &str) -> bool {
    MODELS.contains(&m) || (m.starts_with("claude-") && m.len() < 60 && m.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.'))
}

pub fn valid_effort(e: &str) -> bool {
    EFFORTS.contains(&e)
}

/// Extra tools a card may use without asking: whole MCP servers only (`mcp__<name>`), never Bash/Edit.
pub fn valid_allow(t: &str) -> bool {
    t.strip_prefix("mcp__")
        .map(|n| !n.is_empty() && n.len() <= 60 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(false)
}

/// Card permission mode → Claude Code `--permission-mode`. "normal" (the default) edits files on its own and
/// asks before commands; "auto" lets Claude's own classifier approve; "planejar" only reads and plans.
/// `bypassPermissions` is never offered: an agent created by another agent must keep some check.
pub fn perm_mode(m: Option<&str>) -> Result<&'static str, String> {
    match m.map(str::trim).unwrap_or("") {
        "" | "normal" => Ok("acceptEdits"),
        "auto" => Ok("auto"),
        "planejar" => Ok("plan"),
        other => Err(format!("modo inválido: {other} (use normal, auto ou planejar)")),
    }
}

/// How much freedom a mode gives (planejar < normal < auto): an agent never creates one freer than itself.
pub fn mode_rank(m: &str) -> u8 {
    match m {
        "planejar" => 0,
        "auto" => 2,
        _ => 1,
    }
}

#[cfg(test)]
pub fn command_for(kind: &str, session: Option<&str>, resume: bool, mcp: Option<&Path>, intro: Option<&str>) -> Result<(String, Vec<String>), String> {
    command_for_with(kind, session, resume, mcp, intro, None, None, &[], None)
}

#[allow(clippy::too_many_arguments)]
pub fn command_for_with(
    kind: &str, session: Option<&str>, resume: bool, mcp: Option<&Path>, intro: Option<&str>, model: Option<&str>, effort: Option<&str>,
    allow: &[String], mode: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let s = |x: &str| x.to_string();
    Ok(match kind {
        "claude" => {
            let mut a = Vec::new();
            if let Some(id) = session {
                if !is_uuid(id) {
                    return Err("id de sessão inválido".into());
                }
                a.push(s(if resume { "--resume" } else { "--session-id" }));
                a.push(s(id));
            }
            a.extend([s("--permission-mode"), s(perm_mode(mode)?)]);
            if let Some(bad) = allow.iter().find(|t| !valid_allow(t)) {
                return Err(format!("permissão inválida: {bad} (só servidores MCP inteiros, ex.: mcp__roblox-studio)"));
            }
            if let Some(m) = mcp {
                // the Orquestra tools only talk and post notes: no approval prompt for them
                a.extend([s("--mcp-config"), m.display().to_string(), s("--allowedTools"), s("mcp__orquestra")]);
                a.extend(allow.iter().cloned());
            } else if !allow.is_empty() {
                a.push(s("--allowedTools"));
                a.extend(allow.iter().cloned());
            }
            if let Some(t) = intro {
                a.extend([s("--append-system-prompt"), s(t)]);
            }
            if let Some(m) = model.filter(|m| !m.is_empty()) {
                if !valid_model(m) {
                    return Err(format!("modelo inválido: {m}"));
                }
                a.extend([s("--model"), s(m)]);
            }
            if let Some(e) = effort.filter(|e| !e.is_empty()) {
                if !valid_effort(e) {
                    return Err(format!("esforço inválido: {e}"));
                }
                a.extend([s("--effort"), s(e)]);
            }
            (s("claude"), a)
        }
        "codex" => (s("codex"), vec![]),
        "cmd" => (s("cmd.exe"), vec![]),
        "powershell" => (s("powershell.exe"), vec![s("-NoLogo")]),
        other => return Err(format!("tipo de cartão desconhecido: {other}")),
    })
}

fn sink(on: Channel<Value>) -> crate::pty::Sink {
    Box::new(move |e| {
        let _ = on.send(match e {
            PtyEvent::Data(d) => json!({ "t": "data", "b64": B64.encode(d) }),
            PtyEvent::Exit(c) => json!({ "t": "exit", "code": c }),
        });
    })
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn pty_spawn(
    app: AppHandle, p: State<Ptys>, id: String, kind: String, cwd: String, cols: u16, rows: u16, session: Option<String>, resume: bool,
    name: Option<String>, role: Option<String>, model: Option<String>, effort: Option<String>, allow: Option<Vec<String>>, mode: Option<String>, on: Channel<Value>,
) -> Result<(), String> {
    // every card terminal carries its Orquestra address: a Claude typed by hand in a CMD/PowerShell
    // card picks it up through the user-level MCP entry and gets the same tools as a Claude card
    let token = crate::mcp::new_token(&id);
    let env = card_env(&id, &token);
    let (mcp, intro) = if kind == "claude" {
        let path = app.path().app_config_dir().map_err(|e| e.to_string())?.join("mcp").join(format!("{id}.json"));
        save_doc(&path, &crate::mcp::client_config(&id, &token))?;
        if let Some(s) = &session {
            crate::hooks::forget(s); // a restarted card starts unknown, never with an old "pronto"
        }
        if role.as_deref() == Some("maestro") {
            let _ = write_rules(&app, Path::new(&cwd));
        }
        (Some(path), Some(crate::mcp::intro(name.as_deref().unwrap_or("Agente"), role.as_deref().unwrap_or("trabalhador"))))
    } else {
        (None, None)
    };
    let (prog, mut args) = command_for_with(&kind, session.as_deref(), resume, mcp.as_deref(), intro.as_deref(), model.as_deref(), effort.as_deref(), &allow.unwrap_or_default(), mode.as_deref())?;
    let prog = match (kind.as_str(), pick(&prog, &path_dirs())) {
        ("claude" | "codex", Some((p, pre))) => {
            args.splice(0..0, pre);
            p
        }
        _ => prog,
    };
    let dir = if cwd.trim().is_empty() { dirs::home_dir().unwrap_or_default() } else { PathBuf::from(cwd) };
    if !dir.is_dir() {
        return Err(format!("a pasta não existe: {}", dir.display()));
    }
    p.spawn_env(&id, &prog, &args, &env, &dir, cols.max(20), rows.max(5), sink(on))
}

const DEFAULT_RULES: &str = include_str!("orquestra-regras.md");

fn rules_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map(|d| d.join("orquestra-regras.md")).map_err(|e| e.to_string())
}

/// The user's rules for the Maestro (models, effort, team size, playbooks); the default until edited.
pub fn rules(app: &AppHandle) -> String {
    rules_path(app).ok().and_then(|p| std::fs::read_to_string(p).ok()).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_RULES.to_string())
}

pub fn set_rules(app: &AppHandle, text: &str) -> Result<(), String> {
    let p = rules_path(app)?;
    if text.trim().is_empty() || text.trim() == DEFAULT_RULES.trim() {
        let _ = std::fs::remove_file(p);
        return Ok(());
    }
    std::fs::write(p, text).map_err(|e| e.to_string())
}

pub fn default_rules() -> &'static str {
    DEFAULT_RULES
}

/// Which playbook fits the project folder.
pub fn area(dir: &Path) -> &'static str {
    let has = |f: &str| dir.join(f).exists();
    if has("src-tauri") || has("Cargo.toml") {
        "Rust / Tauri"
    } else if has("default.project.json") || has("wally.toml") || has("aftman.toml") || has("rokit.toml") {
        "Roblox (Luau)"
    } else if has("remotion.config.ts") || has("remotion.config.js") {
        "Vídeos"
    } else if has("package.json") || has("index.html") {
        "Sites"
    } else {
        "geral (use o bom senso)"
    }
}

/// The Maestro reads the rules from its project: `.orquestra/regras.md`, with the detected area on top.
fn write_rules(app: &AppHandle, cwd: &Path) -> Result<(), String> {
    let dir = cwd.join(".orquestra");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let text = format!("> Área deste projeto: **{}**. Use o playbook dessa área.\n\n{}", area(cwd), rules(app));
    std::fs::write(dir.join("regras.md"), text).map_err(|e| e.to_string())
}

/// Environment given to a card terminal: its Orquestra address (`ILHA_ORQ_URL`).
pub fn card_env(card: &str, token: &str) -> Vec<(String, String)> {
    vec![("ILHA_ORQ_URL".to_string(), crate::mcp::card_url(card, token))]
}

#[tauri::command]
pub fn pty_attach(p: State<Ptys>, id: String, on: Channel<Value>) -> Result<String, String> {
    p.attach(&id, sink(on)).map(|b| B64.encode(b))
}

#[tauri::command]
pub fn pty_write(p: State<Ptys>, id: String, data: String) -> Result<(), String> {
    p.write(&id, data.as_bytes())
}

#[tauri::command]
pub fn pty_resize(p: State<Ptys>, id: String, cols: u16, rows: u16) -> Result<(), String> {
    p.resize(&id, cols.max(20), rows.max(5))
}

#[tauri::command]
pub fn pty_kill(p: State<Ptys>, id: String) {
    p.kill(&id);
}

#[tauri::command]
pub fn pty_alive(p: State<Ptys>, id: String) -> bool {
    p.alive(&id)
}

/// Exit code of a card's process that ended (e.g. while the Orquestra window was closed).
#[tauri::command]
pub fn pty_exit_code(p: State<Ptys>, id: String) -> Option<i32> {
    p.exit_code(&id)
}

/// Which agent CLIs are installed (cmd/powershell always are).
#[tauri::command]
pub async fn pty_which() -> Vec<String> {
    // `where` twice takes ~150 ms: never on the main thread
    tauri::async_runtime::spawn_blocking(which_now).await.unwrap_or_else(|_| vec!["cmd".into(), "powershell".into()])
}

fn which_now() -> Vec<String> {
    let mut out = vec!["cmd".to_string(), "powershell".to_string()];
    for k in ["claude", "codex"] {
        let found = std::process::Command::new("where")
            .arg(k)
            .creation_flags_no_window()
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if found {
            out.insert(0, k.to_string());
        }
    }
    out
}

trait NoWindow {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}
impl NoWindow for std::process::Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_cartao_leva_o_endereco() {
        let env = card_env("abc", "segredo");
        assert_eq!(env, vec![("ILHA_ORQ_URL".to_string(), crate::mcp::card_url("abc", "segredo"))]);
    }

    #[test]
    fn acha_exe_ou_cmd() {
        let d = std::env::temp_dir().join(format!("ilha-which-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("codex"), "#!/bin/sh").unwrap();
        std::fs::write(d.join("codex.cmd"), "@echo off").unwrap();
        let (p, pre) = pick("codex", std::slice::from_ref(&d)).unwrap();
        assert_eq!(p, "cmd.exe");
        assert_eq!(pre, ["/c".to_string(), d.join("codex.cmd").display().to_string()]);
        std::fs::write(d.join("codex.exe"), "MZ").unwrap();
        let (p, pre) = pick("codex", std::slice::from_ref(&d)).unwrap();
        assert_eq!(p, d.join("codex.exe").display().to_string());
        assert!(pre.is_empty());
        assert!(pick("nao-existe-xyz", &[d]).is_none());
    }

    #[test]
    fn modelo_e_esforco() {
        let u = Some("0b5e7c1a-1111-4222-8333-944455556666");
        let (_, a) = command_for_with("claude", u, false, None, None, Some("sonnet"), Some("high"), &[], None).unwrap();
        let i = a.iter().position(|x| x == "--model").unwrap();
        assert_eq!(a[i + 1], "sonnet");
        let j = a.iter().position(|x| x == "--effort").unwrap();
        assert_eq!(a[j + 1], "high");
        assert!(command_for_with("claude", u, false, None, None, Some("x & calc"), None, &[], None).is_err());
        assert!(command_for_with("claude", u, false, None, None, None, Some("turbo"), &[], None).is_err());
        let (_, a) = command_for_with("cmd", None, false, None, None, Some("sonnet"), Some("high"), &[], None).unwrap();
        assert!(a.is_empty());
    }

    #[test]
    fn session_precisa_ser_uuid() {
        assert!(command_for("claude", Some("a b & calc"), false, None, None).is_err());
        assert!(command_for("claude", Some("0b5e7c1a-1111-4222-8333-944455556666"), false, None, None).is_ok());
    }

    #[test]
    fn orq_roundtrip() {
        let p = std::env::temp_dir().join(format!("ilha-orq-{}", std::process::id())).join("orquestra.json");
        let _ = std::fs::remove_file(&p);
        assert_eq!(load_doc(&p), empty_doc());
        let v = json!({ "cards": [{ "id": "a", "name": "Maestro" }], "links": [], "view": { "x": 1, "y": 2, "z": 1.5 } });
        save_doc(&p, &v).unwrap();
        assert_eq!(load_doc(&p), v);
        std::fs::write(&p, "{quebrado").unwrap();
        assert_eq!(load_doc(&p), empty_doc());
    }

    #[test]
    fn comando_claude() {
        let u = "0b5e7c1a-1111-4222-8333-944455556666";
        let (p, a) = command_for("claude", Some(u), false, None, None).unwrap();
        assert_eq!(p, "claude");
        assert_eq!(a, ["--session-id", u, "--permission-mode", "acceptEdits"]);
        let (_, a) = command_for("claude", Some(u), true, None, None).unwrap();
        assert_eq!(a[..2], ["--resume", u]);
        assert!(command_for("xyz", None, false, None, None).is_err());
    }

    #[test]
    fn comando_claude_com_mcp() {
        let m = std::path::PathBuf::from("C:/x/mcp/a.json");
        let (_, a) = command_for("claude", Some("0b5e7c1a-1111-4222-8333-944455556666"), false, Some(&m), Some("Você é o Maestro")).unwrap();
        let i = a.iter().position(|x| x == "--mcp-config").unwrap();
        assert_eq!(a[i + 1], m.display().to_string());
        let k = a.iter().position(|x| x == "--allowedTools").unwrap();
        assert_eq!(a[k + 1], "mcp__orquestra");
        let j = a.iter().position(|x| x == "--append-system-prompt").unwrap();
        assert_eq!(a[j + 1], "Você é o Maestro");
        let (_, a) = command_for("cmd", None, false, Some(&m), None).unwrap();
        assert!(a.is_empty());
    }
    #[test]
    fn permissoes_extras_so_de_servidores_mcp() {
        let u = Some("0b5e7c1a-1111-4222-8333-944455556666");
        let m = std::path::PathBuf::from(r"C:\x\mcp.json");
        let extra = vec!["mcp__roblox-studio".to_string()];
        let (_, a) = command_for_with("claude", u, false, Some(&m), None, None, None, &extra, None).unwrap();
        let k = a.iter().position(|x| x == "--allowedTools").unwrap();
        assert_eq!(a[k + 1], "mcp__orquestra");
        assert_eq!(a[k + 2], "mcp__roblox-studio");
        // only whole MCP servers: never Bash, Edit or anything with spaces/parentheses
        for bad in ["Bash", "Bash(rm -rf *)", "mcp__", "mcp__a b", "Edit", "mcp__x;calc"] {
            assert!(command_for_with("claude", u, false, Some(&m), None, None, None, &[bad.to_string()], None).is_err(), "{bad}");
        }
        assert!(valid_allow("mcp__roblox-studio") && valid_allow("mcp__memoria"));
    }

    #[test]
    fn modo_de_permissao_por_cartao() {
        let u = Some("0b5e7c1a-1111-4222-8333-944455556666");
        let modo = |m: Option<&str>| {
            let (_, a) = command_for_with("claude", u, false, None, None, None, None, &[], m).unwrap();
            let i = a.iter().position(|x| x == "--permission-mode").unwrap();
            a[i + 1].clone()
        };
        assert_eq!(modo(None), "acceptEdits");
        assert_eq!(modo(Some("normal")), "acceptEdits");
        assert_eq!(modo(Some("auto")), "auto");
        assert_eq!(modo(Some("planejar")), "plan");
        for bad in ["bypassPermissions", "dontAsk", "auto & calc"] {
            assert!(command_for_with("claude", u, false, None, None, None, None, &[], Some(bad)).is_err(), "{bad}");
        }
        assert!(mode_rank("planejar") < mode_rank("normal") && mode_rank("normal") < mode_rank("auto"));
        assert_eq!(mode_rank(""), mode_rank("normal"));
    }
}
