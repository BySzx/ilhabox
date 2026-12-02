//! Proof of every clock-in: a picture of the Batida Online page right after "Bater Ponto", with a
//! band below it stamped with the date, time, result and the PC's name. Saved in
//! Pictures\IlhaBox\Ponto and never deleted by the app.

use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, FillRect, GetDC, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_TOP, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HGDIOBJ, OUT_DEFAULT_PRECIS, SRCCOPY, TRANSPARENT,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

const BAND: i32 = 92;

pub fn folder() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join(r"Pictures\IlhaBox\ponto")
}

fn text(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Window picture plus the stamp, as top-down BGRA.
unsafe fn shoot(hwnd: HWND, lines: [&str; 2]) -> Option<(u32, u32, Vec<u8>)> {
    let mut r = RECT::default();
    GetWindowRect(hwnd, &mut r).ok()?;
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if w < 50 || h < 50 {
        return None;
    }
    let total = h + BAND;
    let screen = GetDC(None);
    let mem = CreateCompatibleDC(Some(screen));
    let bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: w, biHeight: -total, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let Ok(bmp) = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        return None;
    };
    let old = SelectObject(mem, HGDIOBJ(bmp.0));
    // PW_RENDERFULLCONTENT: Chromium draws itself even when covered by another window.
    let printed = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(2)).as_bool();
    let page = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
    let black = page.chunks_exact(4).step_by(97).filter(|p| p[0] < 8 && p[1] < 8 && p[2] < 8).count() * 100 / (page.len() / 4 / 97).max(1);
    // Some GPU setups hand back a black window: then copy what is on the screen.
    if !printed || black > 95 {
        let _ = BitBlt(mem, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY);
    }

    let band = RECT { left: 0, top: h, right: w, bottom: total };
    let bg = CreateSolidBrush(COLORREF(0x0020_1A14));
    FillRect(mem, &band, bg);
    let _ = DeleteObject(HGDIOBJ(bg.0));
    SetBkMode(mem, TRANSPARENT);
    let font = |size: i32, weight: i32| CreateFontW(size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, FF_DONTCARE.0 as u32, w!("Segoe UI"));
    let big = font(34, FW_SEMIBOLD.0 as i32);
    let small = font(22, FW_NORMAL.0 as i32);
    let flags = DT_LEFT | DT_TOP | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
    let prev = SelectObject(mem, HGDIOBJ(big.0));
    SetTextColor(mem, COLORREF(0x00FF_FFFF));
    let mut t1 = text(lines[0]);
    let mut r1 = RECT { left: 18, top: h + 10, right: w - 18, bottom: h + 52 };
    DrawTextW(mem, &mut t1, &mut r1, flags);
    SelectObject(mem, HGDIOBJ(small.0));
    SetTextColor(mem, COLORREF(0x00D0_D0D0));
    let mut t2 = text(lines[1]);
    let mut r2 = RECT { left: 18, top: h + 54, right: w - 18, bottom: total - 6 };
    DrawTextW(mem, &mut t2, &mut r2, flags);
    SelectObject(mem, prev);
    let _ = DeleteObject(HGDIOBJ(big.0));
    let _ = DeleteObject(HGDIOBJ(small.0));

    let len = (w * total * 4) as usize;
    let pixels = std::slice::from_raw_parts(bits as *const u8, len).to_vec();
    SelectObject(mem, old);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    let _ = DeleteDC(mem);
    ReleaseDC(None, screen);
    Some((w as u32, total as u32, pixels))
}

fn png(w: u32, h: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    let rgb: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().ok()?;
        wr.write_image_data(&rgb).ok()?;
    }
    Some(out)
}

/// Saves the proof; returns its path. `status` goes into the file name ("registrado", "erro", "sem resposta").
pub fn save(hwnd: HWND, status: &str, answer: &str) -> Option<PathBuf> {
    let t = unsafe { GetLocalTime() };
    let quando = format!("{:02}/{:02}/{:04} às {:02}:{:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute, t.wSecond);
    let pc = std::env::var("COMPUTERNAME").unwrap_or_default();
    let l1 = if status == "teste" { format!("TESTE · nenhum ponto foi batido · {quando}") } else { format!("Ponto batido em {quando} · {status}") };
    let l2 = format!("Resposta da Ahgora: {} · PC {pc} · IlhaBox", if answer.is_empty() { "(nenhuma)" } else { answer });
    let (w, h, px) = unsafe { shoot(hwnd, [&l1, &l2]) }?;
    let bytes = png(w, h, &px)?;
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
