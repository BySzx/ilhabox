//! Sound on the PC for the Música screen: the per-app mixer (volume, mute and a live level for each
//! program playing sound) and the visualizer (what the speakers are playing, captured in loopback
//! and split into frequency bands). The visualizer only runs while the phone keeps asking for it.

use crate::{diag, fast, pc};
use parking_lot::Mutex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::thread;
use std::time::Duration;
use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eConsole, eRender, AudioSessionStateExpired, IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};

fn speakers() -> windows::core::Result<IMMDevice> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole)
    }
}

// ---------------------------------------------------------------- mixer

fn exe_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let file = path.rsplit('\\').next().unwrap_or(&path).to_string();
            file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(&file).to_string()
        })
    }
}

/// How a program shows up in the mixer.
fn label(exe: &str) -> String {
    match exe.to_lowercase().as_str() {
        "chrome" => "Chrome".into(),
        "msedge" => "Edge".into(),
        "brave" => "Brave".into(),
        "firefox" => "Firefox".into(),
        "spotify" => "Spotify".into(),
        "ms-teams" | "teams" => "Teams".into(),
        "whatsapp" | "whatsapp.root" => "WhatsApp".into(),
        "discord" => "Discord".into(),
        "zoom" => "Zoom".into(),
        "ilhabox" => "IlhaBox".into(),
        _ => {
            let mut c = exe.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

struct Session {
    name: String,
    volume: ISimpleAudioVolume,
    meter: Option<IAudioMeterInformation>,
}

fn sessions() -> windows::core::Result<Vec<Session>> {
    unsafe {
        let manager: IAudioSessionManager2 = speakers()?.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let mut out = Vec::new();
        for i in 0..list.GetCount()? {
            let Ok(ctl) = list.GetSession(i) else { continue };
            if ctl.GetState().is_ok_and(|s| s == AudioSessionStateExpired) {
                continue;
            }
            let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            let name = if ctl2.IsSystemSoundsSession().0 == 0 {
                "Sons do sistema".to_string()
            } else {
                match ctl2.GetProcessId().ok().and_then(exe_name) {
                    Some(exe) => label(&exe),
                    None => continue,
                }
            };
            let Ok(volume) = ctl.cast::<ISimpleAudioVolume>() else { continue };
            out.push(Session { name, volume, meter: ctl.cast::<IAudioMeterInformation>().ok() });
        }
        Ok(out)
    }
}

/// Programs with sound, one row each (a program with several sessions shows once).
pub fn mixer() -> Result<Value, String> {
    let mut rows: BTreeMap<String, (f32, bool, f32)> = BTreeMap::new();
    for s in sessions().map_err(|e| e.message())? {
        let (vol, mute, peak) = unsafe { (s.volume.GetMasterVolume().unwrap_or(1.0), s.volume.GetMute().is_ok_and(|m| m.as_bool()), s.meter.as_ref().and_then(|m| m.GetPeakValue().ok()).unwrap_or(0.0)) };
        let e = rows.entry(s.name).or_insert((vol, mute, 0.0));
        e.2 = e.2.max(peak);
    }
    let mut list: Vec<Value> = rows.into_iter().map(|(nome, (v, m, p))| json!({ "nome": nome, "volume": (v * 100.0).round(), "mudo": m, "nivel": (p * 100.0).round() })).collect();
    list.sort_by_key(|r| (r["nome"] == "Sons do sistema", std::cmp::Reverse((r["nivel"].as_f64().unwrap_or(0.0) * 10.0) as i64)));
    Ok(json!(list))
}

pub fn mixer_set(nome: &str, volume: Option<f64>, mute: Option<bool>) -> Result<Value, String> {
    for s in sessions().map_err(|e| e.message())?.into_iter().filter(|s| s.name == nome) {
        unsafe {
            if let Some(v) = volume {
                s.volume.SetMasterVolume((v.clamp(0.0, 100.0) / 100.0) as f32, std::ptr::null()).map_err(|e| e.message())?;
            }
            if let Some(m) = mute {
                s.volume.SetMute(m, std::ptr::null()).map_err(|e| e.message())?;
            }
        }
    }
    mixer()
}

// ---------------------------------------------------------------- visualizer

const BANDS: usize = 28;
const N: usize = 2048;
static WANTED_UNTIL: AtomicI64 = AtomicI64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);
static LAST_ERR: Mutex<String> = Mutex::new(String::new());

/// The phone has the visualizer on screen: keep it running for the next few seconds.
pub fn want_visualizer() -> Result<Value, String> {
    WANTED_UNTIL.store(pc::now_ms() + 5000, Ordering::SeqCst);
    if !RUNNING.swap(true, Ordering::SeqCst) {
        thread::spawn(|| {
            if let Err(e) = capture() {
                diag::log(&format!("visualizador: {}", e.message()));
                *LAST_ERR.lock() = e.message();
            }
            RUNNING.store(false, Ordering::SeqCst);
        });
    }
    let err = LAST_ERR.lock().clone();
    Ok(json!({ "erro": (!err.is_empty()).then_some(err) }))
}

/// In-place radix-2 FFT.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Bands 40 Hz–16 kHz on a log scale, each 0–1.
fn bands(samples: &[f32], rate: f32) -> Vec<f32> {
    let mut re: Vec<f32> = samples.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos())).collect();
    let mut im = vec![0.0; N];
    fft(&mut re, &mut im);
    let bin = |f: f32| ((f / rate * N as f32) as usize).clamp(1, N / 2 - 1);
    (0..BANDS)
        .map(|b| {
            let lo = 40.0 * (16000.0f32 / 40.0).powf(b as f32 / BANDS as f32);
            let hi = 40.0 * (16000.0f32 / 40.0).powf((b + 1) as f32 / BANDS as f32);
            let (a, z) = (bin(lo), bin(hi).max(bin(lo) + 1));
            let mag = (a..z).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).fold(0.0f32, f32::max) / (N as f32 / 4.0);
            let db = 20.0 * mag.max(1e-6).log10();
            ((db + 60.0) / 60.0).clamp(0.0, 1.0)
        })
        .collect()
}

/// The last ~20 ms of sound as 128 points, starting where the wave rises through zero so the
/// oscilloscope holds still instead of jittering sideways.
fn waveform(s: &[f32]) -> Vec<f32> {
    const SPAN: usize = 1024;
    let from = s.len() - SPAN - 512;
    let start = (from..from + 511).find(|&i| s[i] <= 0.0 && s[i + 1] > 0.0).unwrap_or(from);
    (0..128).map(|k| (s[start + k * SPAN / 128] * 1000.0).round() / 1000.0).collect()
}

fn capture() -> windows::core::Result<()> {
    unsafe {
        let client: IAudioClient = speakers()?.Activate(CLSCTX_ALL, None)?;
        let fmt: *mut WAVEFORMATEX = client.GetMixFormat()?;
        let (rate, channels, bits) = ((*fmt).nSamplesPerSec as f32, (*fmt).nChannels as usize, (*fmt).wBitsPerSample);
        let init = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None);
        CoTaskMemFree(Some(fmt as *const _));
        init?;
        let cap: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        *LAST_ERR.lock() = String::new();
        let mut ring = vec![0.0f32; N];
        let mut pos = 0usize;
        let mut quiet = 0u32;
        while pc::now_ms() < WANTED_UNTIL.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(33));
            let mut got = false;
            while cap.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let silent = flags & 2 != 0;
                for f in 0..frames as usize {
                    let v = if silent || data.is_null() {
                        0.0
                    } else if bits == 32 {
                        let p = data as *const f32;
                        (0..channels).map(|c| *p.add(f * channels + c)).sum::<f32>() / channels as f32
                    } else {
                        let p = data as *const i16;
                        (0..channels).map(|c| *p.add(f * channels + c) as f32 / 32768.0).sum::<f32>() / channels as f32
                    };
                    ring[pos] = v;
                    pos = (pos + 1) % N;
                }
                cap.ReleaseBuffer(frames)?;
                got = true;
            }
            // Nothing playing: Windows sends no packets; a few empty frames let the bars fall.
            quiet = if got { 0 } else { quiet + 1 };
            if quiet > 6 {
                continue;
            }
            let ordered: Vec<f32> = ring[pos..].iter().chain(&ring[..pos]).map(|v| if got { *v } else { 0.0 }).collect();
            let b: Vec<f32> = bands(&ordered, rate).into_iter().map(|v| (v * 100.0).round() / 100.0).collect();
            fast::send_panel(&json!({ "t": "viz", "b": b, "w": waveform(&ordered) }).to_string());
        }
        let _ = client.Stop();
    }
    Ok(())
}
