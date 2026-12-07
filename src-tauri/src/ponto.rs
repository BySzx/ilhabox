//! Clock-in through the company's Ahgora "Batida Online" browser extension, exactly as by hand: the
//! extension's own page opens in a browser tab, matrícula and senha are filled through UI Automation
//! (straight into those two fields, never typed into whatever window is in front), "Bater Ponto" is
//! pressed, the answer is read back and the tab closed. Only when the user taps it; nothing is
//! scheduled. Matrícula and senha are kept encrypted with Windows DPAPI (only this Windows user on this
//! PC can open them), never sent to the phone, never returned by any command.

use crate::{bus, diag, pc, watch};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{BSTR, HSTRING};
use windows::Win32::Foundation::{LocalFree, HLOCAL, HWND, LPARAM};
use windows::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationValuePattern, TreeScope_Descendants, UIA_ButtonControlTypeId,
    UIA_ControlTypePropertyId, UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_InvokePatternId, UIA_TextControlTypeId, UIA_ValuePatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_W};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetForegroundWindow, GetWindowTextW, IsWindowVisible};

const TARGET: &str = "IlhaBox/ponto-ahgora";

// ---------------------------------------------------------------- credentials

static LAST: Mutex<Option<Value>> = Mutex::new(None);
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn file(name: &str) -> Option<PathBuf> {
    DIR.get().map(|d| d.join(name))
}

/// Encrypted with Windows DPAPI for this Windows user: the file is useless on another account or PC.
fn protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: plain.len() as u32, pbData: plain.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&input, &HSTRING::from("IlhaBox ponto"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).map_err(|e| e.message())?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as _)));
        Ok(v)
    }
}

fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out).map_err(|e| e.message())?;
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData as _)));
        Ok(v)
    }
}

pub fn save(matricula: &str, senha: &str) -> Result<Value, String> {
    let matricula = matricula.trim();
    if matricula.is_empty() || senha.is_empty() {
        return Err("preencha matrícula e senha".into());
    }
    let path = file("ponto.cred").ok_or("pasta do app indisponível")?;
    let mut plain = json!({ "matricula": matricula, "senha": senha }).to_string().into_bytes();
    let sealed = protect(&plain);
    plain.iter_mut().for_each(|b| *b = 0);
    std::fs::write(&path, sealed.map_err(|e| format!("não consegui proteger a senha: {e}"))?).map_err(|e| format!("não consegui gravar: {e}"))?;
    match read() {
        Ok((m, _)) if m == matricula => Ok(publish()),
        Ok(_) => Err("gravei, mas li outra matrícula de volta".into()),
        Err(e) => Err(format!("gravei, mas não consegui ler de volta: {e}")),
    }
}

fn publish() -> Value {
    let st = status();
    bus::send("ponto", st.clone(), true);
    st
}

pub fn forget() -> Result<Value, String> {
    if let Some(p) = file("ponto.cred") {
        let _ = std::fs::remove_file(p);
    }
    let _ = unsafe { CredDeleteW(&HSTRING::from(TARGET), CRED_TYPE_GENERIC, None) };
    Ok(publish())
}

fn read() -> Result<(String, String), String> {
    if let Some(data) = file("ponto.cred").and_then(|p| std::fs::read(p).ok()) {
        let plain = unprotect(&data).map_err(|e| format!("não consegui abrir a senha salva: {e}"))?;
        let v: Value = serde_json::from_slice(&plain).map_err(|e| e.to_string())?;
        return match (v["matricula"].as_str(), v["senha"].as_str()) {
            (Some(m), Some(s)) => Ok((m.into(), s.into())),
            _ => Err("arquivo da senha inválido".into()),
        };
    }
    legacy().ok_or_else(|| "matrícula e senha ainda não salvas".into())
}

/// 0.4.4 kept it in the Credential Manager.
fn legacy() -> Option<(String, String)> {
    unsafe {
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        CredReadW(&HSTRING::from(TARGET), CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let user = c.UserName.to_string().unwrap_or_default();
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        let pass = String::from_utf16_lossy(&units);
        CredFree(p as *const _);
        Some((user, pass))
    }
}

pub fn init(dir: &Path) {
    let _ = DIR.set(dir.to_path_buf());
    if let Some(v) = file("ponto.json").and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        *LAST.lock() = Some(v);
    }
    publish();
}

/// What the screens may know: whether it is set up and the last clock-in. Never the password.
pub fn status() -> Value {
    let cred = read();
    json!({
        "matricula": cred.as_ref().ok().map(|c| c.0.clone()),
        "salvo": cred.is_ok(),
        "erro": cred.as_ref().err(),
        "navegador": find_extension().map(|e| format!("{} ({})", e.browser, e.profile)),
        "ultimo": LAST.lock().clone(),
    })
}

// ---------------------------------------------------------------- the extension

#[derive(Clone)]
struct Ext {
    browser: &'static str,
    exe: PathBuf,
    profile: String,
    url: String,
}

const BROWSERS: [(&str, &str, &[&str]); 3] = [
    ("Brave", r"BraveSoftware\Brave-Browser", &[r"BraveSoftware\Brave-Browser\Application\brave.exe"]),
    ("Chrome", r"Google\Chrome", &[r"Google\Chrome\Application\chrome.exe"]),
    ("Edge", r"Microsoft\Edge", &[r"Microsoft\Edge\Application\msedge.exe"]),
];

fn env_dir(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from)
}

fn exe_for(rel: &[&str]) -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(|k| env_dir(k)).flat_map(|base| rel.iter().map(move |r| base.join(r))).find(|p| p.is_file())
}

fn mentions_ahgora(dir: &Path) -> bool {
    let hit = |p: &Path| std::fs::read_to_string(p).map(|t| { let t = t.to_lowercase(); t.contains("ahgora") || t.contains("batida online") }).unwrap_or(false);
    if hit(&dir.join("manifest.json")) {
        return true;
    }
    std::fs::read_dir(dir.join("_locales")).map(|l| l.flatten().any(|d| hit(&d.path().join("messages.json")))).unwrap_or(false)
}

/// The Batida Online extension installed in Brave, Chrome or Edge (any profile), and its page.
fn find_extension() -> Option<Ext> {
    static CACHE: Mutex<Option<(Instant, Option<Ext>)>> = Mutex::new(None);
    if let Some((at, hit)) = CACHE.lock().clone() {
        if at.elapsed() < Duration::from_secs(300) {
            return hit;
        }
    }
    let local = env_dir("LOCALAPPDATA")?;
    let found = BROWSERS.iter().find_map(|(browser, data, exes)| {
        let exe = exe_for(exes)?;
        let user_data = local.join(data).join("User Data");
        let profiles = std::fs::read_dir(&user_data).ok()?.flatten().map(|d| d.file_name().to_string_lossy().into_owned()).filter(|n| n == "Default" || n.starts_with("Profile "));
        for profile in profiles {
            let Ok(exts) = std::fs::read_dir(user_data.join(&profile).join("Extensions")) else { continue };
            for ext in exts.flatten() {
                let id = ext.file_name().to_string_lossy().into_owned();
                let Some(version) = std::fs::read_dir(ext.path()).ok().and_then(|v| v.flatten().map(|d| d.path()).filter(|p| p.is_dir()).max()) else { continue };
                if !mentions_ahgora(&version) {
                    continue;
                }
                let manifest: Value = std::fs::read_to_string(version.join("manifest.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
                let popup = manifest["action"]["default_popup"].as_str().or(manifest["browser_action"]["default_popup"].as_str()).unwrap_or("popup.html");
                return Some(Ext { browser, exe, profile, url: format!("chrome-extension://{id}/{}", popup.trim_start_matches('/')) });
            }
        }
        None
    });
    *CACHE.lock() = Some((Instant::now(), found.clone()));
    found
}

// ---------------------------------------------------------------- clocking in

struct Form {
    hwnd: HWND,
    doc: IUIAutomationElement,
    matricula: IUIAutomationElement,
    senha: IUIAutomationElement,
    botao: IUIAutomationElement,
}

fn name(e: &IUIAutomationElement) -> String {
    unsafe { e.CurrentName().map(|b| b.to_string().to_lowercase()).unwrap_or_default() }
}

fn all(ua: &IUIAutomation, root: &IUIAutomationElement, kind: i32) -> Vec<IUIAutomationElement> {
    unsafe {
        let Ok(cond) = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind)) else { return Vec::new() };
        let Ok(list) = root.FindAll(TreeScope_Descendants, &cond) else { return Vec::new() };
        (0..list.Length().unwrap_or(0)).filter_map(|i| list.GetElement(i).ok()).collect()
    }
}

/// The Batida Online form in this browser window, if it is the page shown.
fn form(ua: &IUIAutomation, hwnd: HWND) -> Option<Form> {
    unsafe {
        let root = ua.ElementFromHandle(hwnd).ok()?;
        let cond = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0)).ok()?;
        let doc = root.FindFirst(TreeScope_Descendants, &cond).ok()?;
        let edits = all(ua, &doc, UIA_EditControlTypeId.0);
        let senha = edits.iter().find(|e| e.CurrentIsPassword().is_ok_and(|b| b.as_bool()) || name(e).contains("senha"))?.clone();
        let matricula = edits.iter().find(|e| name(e).contains("matr"))?.clone();
        let botao = all(ua, &doc, UIA_ButtonControlTypeId.0).into_iter().find(|b| name(b).contains("bater"))?;
        Some(Form { hwnd, doc, matricula, senha, botao })
    }
}

fn browser_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> windows::core::BOOL {
        let out = unsafe { &mut *(out.0 as *mut Vec<HWND>) };
        let mut class = [0u16; 64];
        let n = unsafe { GetClassNameW(hwnd, &mut class) } as usize;
        if unsafe { IsWindowVisible(hwnd) }.as_bool() && String::from_utf16_lossy(&class[..n]) == "Chrome_WidgetWin_1" {
            out.push(hwnd);
        }
        true.into()
    }
    let mut out: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n]).to_lowercase()
}

fn texts(ua: &IUIAutomation, doc: &IUIAutomationElement) -> Vec<String> {
    all(ua, doc, UIA_TextControlTypeId.0).iter().filter_map(|e| unsafe { e.CurrentName() }.ok()).map(|b| b.to_string().trim().to_string()).filter(|t| !t.is_empty()).collect()
}

const WAIT_ANSWER: Duration = Duration::from_secs(45);

/// "Batida registrada com sucesso!" from the address bar (`...#/messages/Batida%20registrada...`).
fn message_in_url(url: &str) -> Option<String> {
    let enc = url.split("/messages/").nth(1)?;
    let bytes = enc.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    let text = String::from_utf8_lossy(&out).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// New text on the page (read fresh from the window), or the message the page put in its address.
fn page_answer(ua: &IUIAutomation, hwnd: HWND, before: &[String]) -> Vec<String> {
    unsafe {
        let Ok(root) = ua.ElementFromHandle(hwnd) else { return Vec::new() };
        for e in all(ua, &root, UIA_EditControlTypeId.0) {
            let url = e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok().and_then(|p| p.CurrentValue().ok()).map(|b| b.to_string()).unwrap_or_default();
            if let Some(m) = message_in_url(&url) {
                return vec![m];
            }
        }
        let Ok(cond) = ua.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0)) else { return Vec::new() };
        let Ok(doc) = root.FindFirst(TreeScope_Descendants, &cond) else { return Vec::new() };
        texts(ua, &doc).into_iter().filter(|t| !before.contains(t) && t.chars().count() > 3).collect()
    }
}

fn ctrl_w() {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } },
    };
    let seq = [key(VK_CONTROL, false), key(VK_W, false), key(VK_W, true), key(VK_CONTROL, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

fn finish(ok: bool, msg: String, proof: Option<PathBuf>) -> Result<Value, String> {
    let proof = proof.map(|p| p.display().to_string());
    diag::log(&format!("ponto: {msg} (comprovante: {})", proof.as_deref().unwrap_or("não salvo")));
    if ok {
        let v = json!({ "em": pc::now_ms(), "msg": msg, "comprovante": proof });
        if let Some(f) = file("ponto.json") {
            let _ = std::fs::write(f, v.to_string());
        }
        *LAST.lock() = Some(v);
        publish();
        Ok(json!({ "msg": msg, "comprovante": proof }))
    } else if proof.is_some() {
        Err(format!("{msg} (print salvo em Imagens\\IlhaBox\\ponto)"))
    } else {
        Err(msg)
    }
}

/// The Batida Online page: a tab already open, else the extension page opened in its browser.
fn open_form(ua: &IUIAutomation, ext: &Ext) -> Result<Form, String> {
    let find = |all_windows: bool| -> Option<Form> {
        let front = unsafe { GetForegroundWindow() };
        let mut list = vec![front];
        list.extend(browser_windows().into_iter().filter(|h| *h != front && (all_windows || ["batida", "ahgora", "ponto"].iter().any(|k| title(*h).contains(k)))));
        list.into_iter().find_map(|h| form(ua, h))
    };
    let mut f = find(false);
    if f.is_none() {
        Command::new(&ext.exe).arg(format!("--profile-directory={}", ext.profile)).arg(&ext.url).spawn().map_err(|e| format!("não consegui abrir o {}: {e}", ext.browser))?;
        let start = Instant::now();
        while f.is_none() && start.elapsed() < Duration::from_secs(15) {
            thread::sleep(Duration::from_millis(500));
            f = find(start.elapsed() > Duration::from_secs(6));
        }
    }
    f.ok_or_else(|| format!("A página da Batida Online não apareceu no {}; tente pela extensão", ext.browser))
}

/// A proof without clocking in: opens the page, fills nothing, presses nothing, takes the picture.
pub fn test_proof() -> Result<Value, String> {
    let ext = find_extension().ok_or("Não achei a extensão Batida Online da Ahgora no Brave, Chrome ou Edge")?;
    let ua = watch::automation().ok_or("UI Automation indisponível")?;
    let f = open_form(&ua, &ext)?;
    thread::sleep(Duration::from_millis(800));
    let path = crate::comprovante::save(f.hwnd, "teste", "nenhum ponto foi batido").ok_or("Não consegui salvar o print de teste")?;
    if unsafe { GetForegroundWindow() } == f.hwnd {
        ctrl_w();
    }
    let _ = Command::new("explorer.exe").arg(&path).spawn();
    Ok(json!({ "arquivo": path.display().to_string() }))
}

/// One clock-in. Blocks for up to ~1 min (the provider can be slow).
pub fn punch() -> Result<Value, String> {
    let (matricula, senha) = read().map_err(|e| format!("Ponto: {e} (Ajustes › Ponto, no PC)"))?;
    let ext = find_extension().ok_or("Não achei a extensão Batida Online da Ahgora no Brave, Chrome ou Edge")?;
    let ua = watch::automation().ok_or("UI Automation indisponível")?;
    let f = open_form(&ua, &ext)?;
    let before = texts(&ua, &f.doc);
    unsafe {
        let set = |e: &IUIAutomationElement, v: &str| -> Result<(), String> {
            let _ = e.SetFocus();
            let p: IUIAutomationValuePattern = e.GetCurrentPatternAs(UIA_ValuePatternId).map_err(|e| e.message())?;
            p.SetValue(&BSTR::from(v)).map_err(|e| e.message())
        };
        set(&f.matricula, &matricula).map_err(|e| format!("não consegui preencher a matrícula: {e}"))?;
        set(&f.senha, &senha).map_err(|e| format!("não consegui preencher a senha: {e}"))?;
        drop(senha);
        thread::sleep(Duration::from_millis(250));
        let b: IUIAutomationInvokePattern = f.botao.GetCurrentPatternAs(UIA_InvokePatternId).map_err(|e| format!("botão Bater Ponto: {}", e.message()))?;
        b.Invoke().map_err(|e| format!("não consegui apertar Bater Ponto: {}", e.message()))?;
    }

    // The answer is whatever new text the page shows after the click. The provider can take a while,
    // and the page swaps its document for a "/messages/..." route, so each look starts from the window.
    let start = Instant::now();
    let mut answer: Vec<String> = Vec::new();
    while answer.is_empty() && start.elapsed() < WAIT_ANSWER {
        thread::sleep(Duration::from_millis(700));
        answer = page_answer(&ua, f.hwnd, &before);
    }
    if answer.is_empty() {
        let proof = crate::comprovante::save(f.hwnd, "sem resposta", "");
        let late = page_answer(&ua, f.hwnd, &before);
        if !late.is_empty() {
            diag::log(&format!("ponto: resposta chegou na hora do print: {}", late.join(" · ")));
        }
        return finish(false, "Apertei Bater Ponto, mas a página não respondeu; confira na aba que ficou aberta".into(), proof);
    }
    let msg: String = answer.join(" · ").chars().take(160).collect();
    let lower = msg.to_lowercase();
    let bad = ["erro", "inválid", "invalid", "incorret", "falh", "não foi", "nao foi", "bloquead"].iter().any(|k| lower.contains(k));
    thread::sleep(Duration::from_millis(400));
    let proof = crate::comprovante::save(f.hwnd, if bad { "erro" } else { "registrado" }, &msg);
    if !bad && unsafe { GetForegroundWindow() } == f.hwnd {
        thread::sleep(Duration::from_millis(1500));
        ctrl_w();
    }
    finish(!bad, msg, proof)
}

#[cfg(test)]
mod tests {
    use super::message_in_url;

    #[test]
    fn mensagem_no_endereco() {
        let u = "chrome-extension://cicgopfednohhlikjdnnkfgikdplefcp/src/browser_action/browser_action.html#/messages/Batida%20registrada%20com%20sucesso!";
        assert_eq!(message_in_url(u).as_deref(), Some("Batida registrada com sucesso!"));
        assert_eq!(message_in_url("chrome-extension://x/popup.html#/"), None);
        assert_eq!(message_in_url("x#/messages/Matr%C3%ADcula%20inv%C3%A1lida").as_deref(), Some("Matrícula inválida"));
    }
}
