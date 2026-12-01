//! Phone screenshot straight into the PC clipboard, ready for Ctrl+V in WhatsApp, Movidesk or any
//! chat. Ctrl+Alt+P from anywhere on the PC (or the button in the settings). A copy is also saved
//! in Pictures\IlhaBox to attach as a file.

use crate::{adb, bus, diag, fast, pc};
use serde_json::{json, Value};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MessageBeep, MB_ICONHAND, MSG, WM_HOTKEY};

const NO_WINDOW: u32 = 0x0800_0000;
const KEEP: usize = 60;

fn screencap() -> Result<Vec<u8>, String> {
    let (exe, serial) = adb::current()?;
    let out = Command::new(exe).args(["-s", &serial, "exec-out", "screencap", "-p"]).creation_flags(NO_WINDOW).output().map_err(|e| e.to_string())?;
    if out.stdout.starts_with(b"\x89PNG") {
        Ok(out.stdout)
    } else {
        Err(format!("o celular não devolveu a imagem: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// 32-bit bottom-up DIB (what Paint, Office and older apps paste) from the PNG.
fn dib(png_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png_bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("imagem grande demais")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    let ch = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        _ => 1,
    };
    let mut out = Vec::with_capacity(40 + w * h * 4);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((w * h * 4) as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for row in (0..h).rev() {
        let line = &buf[row * info.line_size..row * info.line_size + w * ch];
        for px in line.chunks_exact(ch) {
            let (r, g, b) = if ch >= 3 { (px[0], px[1], px[2]) } else { (px[0], px[0], px[0]) };
            out.extend_from_slice(&[b, g, r, 255]);
        }
    }
    Ok(out)
}

fn global(bytes: &[u8]) -> Result<HANDLE, String> {
    unsafe {
        let g: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.message())?;
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            return Err("sem memória".into());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(g);
        Ok(HANDLE(g.0))
    }
}

/// PNG (WhatsApp, browsers, Teams keep the full quality) and DIB (everything else).
fn to_clipboard(png_bytes: &[u8]) -> Result<(), String> {
    let dib = dib(png_bytes)?;
    unsafe {
        let mut opened = false;
        for _ in 0..15 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if !opened {
            return Err("área de transferência ocupada".into());
        }
        let r = (|| {
            EmptyClipboard().map_err(|e| e.message())?;
            SetClipboardData(CF_DIB.0 as u32, Some(global(&dib)?)).map_err(|e| e.message())?;
            let fmt = RegisterClipboardFormatW(w!("PNG"));
            if fmt != 0 {
                let _ = SetClipboardData(fmt, Some(global(png_bytes)?));
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        r
    }
}

fn folder() -> PathBuf {
    let pics = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Pictures");
    pics.join("IlhaBox")
}

fn save(png_bytes: &[u8]) -> Option<PathBuf> {
    let dir = folder();
    std::fs::create_dir_all(&dir).ok()?;
    let t = unsafe { GetLocalTime() };
    let (y, mo, d, h, mi, s) = (t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let path = dir.join(format!("celular {y:04}-{mo:02}-{d:02} {h:02}.{mi:02}.{s:02}.png"));
    std::fs::write(&path, png_bytes).ok()?;
    let mut old: Vec<_> = std::fs::read_dir(&dir).ok()?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("celular ")).map(|e| e.path()).collect();
    old.sort();
    let extra = old.len().saturating_sub(KEEP);
    for p in old.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
    Some(path)
}

/// Takes the print: hides the mouse pointer, captures, copies, flashes the phone screen.
pub fn take() -> Result<Value, String> {
    let pointer = fast::service_on();
    if pointer {
        fast::send_service(r#"{"t":"hide"}"#);
        thread::sleep(Duration::from_millis(120));
    }
    let shot = screencap();
    if pointer {
        fast::send_service(r#"{"t":"flash"}"#);
    }
    let shot = shot?;
    to_clipboard(&shot)?;
    let path = save(&shot);
    let at = pc::now_ms();
    bus::send("print", json!({ "em": at, "arquivo": path.as_ref().map(|p| p.display().to_string()) }), false);
    Ok(json!({ "ok": true, "arquivo": path.map(|p| p.display().to_string()) }))
}

pub fn open_folder() -> Result<Value, String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Command::new("explorer.exe").arg(dir).spawn().map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}

/// Ctrl+Alt+P anywhere on the PC.
pub fn spawn() {
    thread::spawn(|| unsafe {
        if RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, u32::from(b'P')).is_err() {
            diag::log("print: Ctrl+Alt+P já está em uso por outro programa");
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_HOTKEY {
                if let Err(e) = take() {
                    let _ = MessageBeep(MB_ICONHAND);
                    diag::log(&format!("print: {e}"));
                    bus::send("print", json!({ "erro": e }), false);
                }
            }
        }
    });
}
