//! Proof of every clock-in: a print of the whole screen right after "Bater Ponto", like Win+PrtSc,
//! with the Batida Online answer in front and the Windows clock (date and time) in the taskbar.
//! Nothing is drawn on the picture; the details go only into the file name and the PNG's text
//! fields. Saved in Pictures\IlhaBox\ponto and never deleted by the app.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};

pub fn folder() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join(r"Pictures\IlhaBox\ponto")
}

/// The whole monitor the browser is on, taskbar clock included, as top-down BGRA.
unsafe fn shoot(hwnd: HWND) -> Option<(u32, u32, Vec<u8>)> {
    let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !GetMonitorInfoW(mon, &mut mi).as_bool() {
        return None;
    }
    let r = mi.rcMonitor;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let screen = GetDC(None);
    let mem = CreateCompatibleDC(Some(screen));
    let bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let Ok(bmp) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        return None;
    };
    let old = SelectObject(mem, HGDIOBJ(bmp.0));
    let ok = BitBlt(mem, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY).is_ok();
    let pixels = ok.then(|| std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec());
    SelectObject(mem, old);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    let _ = DeleteDC(mem);
    ReleaseDC(None, screen);
    Some((w as u32, h as u32, pixels?))
}

fn png(w: u32, h: u32, bgra: &[u8], notes: &[(&str, String)]) -> Option<Vec<u8>> {
    let rgb: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        for (k, v) in notes {
            let _ = enc.add_itxt_chunk(k.to_string(), v.clone());
        }
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(&rgb).ok()?;
    }
    Some(out)
}

/// Saves the proof; returns its path. `status` goes into the file name ("registrado", "erro", "sem resposta").
pub fn save(hwnd: HWND, status: &str, answer: &str) -> Option<PathBuf> {
    unsafe {
        // Only a minimized browser is restored; a maximized one stays as it is.
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    thread::sleep(Duration::from_millis(350));
    let t = unsafe { GetLocalTime() };
    let (w, h, px) = unsafe { shoot(hwnd) }?;
    let quando = format!("{:02}/{:02}/{:04} {:02}:{:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute, t.wSecond);
    let notes = [
        ("Title", if status == "teste" { "Teste do comprovante (nenhum ponto foi batido)".to_string() } else { format!("Ponto: {status}") }),
        ("Creation Time", quando),
        ("Comment", format!("Resposta da Ahgora: {}", if answer.is_empty() { "(nenhuma)" } else { answer })),
        ("Source", format!("IlhaBox no PC {}", std::env::var("COMPUTERNAME").unwrap_or_default())),
    ];
    let bytes = png(w, h, &px, &notes)?;
    let dir = folder();
    std::fs::create_dir_all(&dir).ok()?;
    let path = free(&dir, &name(t.wHour, t.wMinute, t.wDay, t.wMonth, t.wYear, status));
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

/// "Manha-08h00-02-12-26": the user's format, with h and - where Windows forbids : and /.
fn name(hour: u16, min: u16, day: u16, month: u16, year: u16, status: &str) -> String {
    let period = match hour {
        0..=11 => "Manha",
        12..=17 => "Tarde",
        _ => "Noite",
    };
    let problem = match status {
        "registrado" => String::new(),
        s => format!("-{}", s.to_uppercase().replace(' ', "-")),
    };
    format!("{period}-{hour:02}h{min:02}-{day:02}-{month:02}-{:02}{problem}", year % 100)
}

/// Never overwrites: a second print in the same minute gets " (2)".
fn free(dir: &std::path::Path, base: &str) -> PathBuf {
    let mut path = dir.join(format!("{base}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).png"));
        n += 1;
    }
    path
}

pub fn open_folder() -> Result<serde_json::Value, String> {
    let dir = folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer.exe").arg(dir).spawn().map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "ok": true }))
}


#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn nome_no_formato_do_usuario() {
        assert_eq!(name(8, 0, 2, 12, 2026, "registrado"), "Manha-08h00-02-12-26");
        assert_eq!(name(13, 5, 2, 12, 2026, "registrado"), "Tarde-13h05-02-12-26");
        assert_eq!(name(18, 2, 2, 12, 2026, "erro"), "Noite-18h02-02-12-26-ERRO");
        assert_eq!(name(7, 59, 3, 1, 2027, "sem resposta"), "Manha-07h59-03-01-27-SEM-RESPOSTA");
        assert_eq!(name(8, 39, 2, 12, 2026, "teste"), "Manha-08h39-02-12-26-TESTE");
    }
}
