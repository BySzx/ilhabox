//! PC readings for the Início, Sistema, Status and Automação screens: processor, graphics, memory,
//! network, disks, the programs using the most processor, the volume, and whether a program is using
//! the microphone (a call: the ON AIR sign). One reading a second on the "sys" topic.

use crate::{bus, diag};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::thread;
use std::time::{Duration, Instant};
use sysinfo::{Disks, Gpus, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

fn mb(bytes: u64) -> f64 {
    (bytes as f64 / 1_048_576.0 * 10.0).round() / 10.0
}

// ---------------------------------------------------------------- volume

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)
    }
}

fn volume() -> Option<Value> {
    let e = endpoint().ok()?;
    unsafe { Some(json!({ "nivel": (e.GetMasterVolumeLevelScalar().ok()? * 100.0).round(), "mudo": e.GetMute().ok()?.as_bool() })) }
}

/// Volume 0–100 and/or mute from the phone.
pub fn set_volume(level: Option<f64>, mute: Option<bool>) -> Result<Value, String> {
    let e = endpoint().map_err(|e| e.message())?;
    unsafe {
        if let Some(l) = level {
            e.SetMasterVolumeLevelScalar((l.clamp(0.0, 100.0) / 100.0) as f32, std::ptr::null()).map_err(|e| e.message())?;
        }
        if let Some(m) = mute {
            e.SetMute(m, std::ptr::null()).map_err(|e| e.message())?;
        }
    }
    volume().ok_or_else(|| "volume indisponível".into())
}

// ---------------------------------------------------------------- microphone

/// A program holding the microphone right now (Windows notes start and stop times per program;
/// a start with no stop means in use). Returns its name.
fn mic_in_use() -> Option<String> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    let root = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone").ok()?;
    let busy = |k: &RegKey| k.get_value::<u64, _>("LastUsedTimeStop").is_ok_and(|v| v == 0) && k.get_value::<u64, _>("LastUsedTimeStart").is_ok_and(|v| v > 0);
    let packaged = root.enum_keys().flatten().filter(|n| n != "NonPackaged").find(|n| root.open_subkey(n).is_ok_and(|k| busy(&k))).map(|n| {
        let base = n.split('_').next().unwrap_or(&n).to_string();
        base.rsplit('.').next().unwrap_or(&base).to_string()
    });
    packaged.or_else(|| {
        let np = root.open_subkey("NonPackaged").ok()?;
        np.enum_keys().flatten().find(|n| np.open_subkey(n).is_ok_and(|k| busy(&k))).map(|n| {
            let file = n.rsplit('#').next().unwrap_or(&n);
            file.trim_end_matches(".exe").trim_end_matches(".EXE").to_string()
        })
    })
}

// ---------------------------------------------------------------- network latency

/// Time to open a connection to GitHub (always reachable here: the updates come from it).
fn ping(addr: &mut Option<(SocketAddr, Instant)>) -> Option<u64> {
    if addr.as_ref().is_none_or(|(_, at)| at.elapsed() > Duration::from_secs(300)) {
        *addr = ("github.com", 443).to_socket_addrs().ok()?.next().map(|a| (a, Instant::now()));
    }
    let (a, _) = (*addr)?;
    let t = Instant::now();
    TcpStream::connect_timeout(&a, Duration::from_millis(1500)).ok()?;
    Some(t.elapsed().as_millis() as u64)
}

// ---------------------------------------------------------------- loop

pub fn spawn() {
    thread::spawn(|| {
        let (Ok(mut sys), Ok(mut nets), Ok(mut disks)) = (System::new(), Networks::new_with_refreshed_list(), Disks::new_with_refreshed_list()) else {
            return diag::log("leituras do PC indisponíveis");
        };
        let mut gpus = Gpus::new_with_refreshed_list().ok();
        sys.refresh_cpu_all();
        let cpu_name = sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
        let cores = sys.cpus().len().max(1) as f32;
        let mut addr = None;
        let (mut top, mut disk_list, mut lat, mut vol, mut mic) = (Value::Null, Value::Null, None, None, None);
        let mut last_net = Instant::now();
        let mut tick: u64 = 0;
        diag::log(&format!("leituras do PC: {cpu_name}, {} núcleos", cores));
        loop {
            thread::sleep(Duration::from_millis(1000));
            tick += 1;
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            nets.refresh(true);
            let secs = last_net.elapsed().as_secs_f64().max(0.2);
            last_net = Instant::now();
            let (rx, tx) = nets.iter().fold((0u64, 0u64), |(r, t), (_, n)| (r + n.received(), t + n.transmitted()));
            if let Some(g) = gpus.as_mut() {
                g.refresh(false);
            }
            let gpu = gpus.as_ref().and_then(|g| g.iter().max_by(|a, b| a.usage().unwrap_or(0.0).total_cmp(&b.usage().unwrap_or(0.0)))).map(|g| {
                json!({
                    "nome": g.model().unwrap_or(""),
                    "uso": g.usage().map(|u| u.round()),
                    "vram_usada": g.used_memory().map(mb),
                    "vram_total": g.total_memory().map(mb),
                })
            });
            if tick % 3 == 1 {
                sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing().with_cpu().with_exe(UpdateKind::OnlyIfNotSet));
                let mut by: HashMap<String, (f32, u32)> = HashMap::new();
                for p in sys.processes().values() {
                    let name = p.name().to_string_lossy().trim_end_matches(".exe").to_string();
                    if name.is_empty() || name == "System Idle Process" || name == "Idle" {
                        continue;
                    }
                    let e = by.entry(name).or_default();
                    e.0 += p.cpu_usage() / cores;
                    e.1 += 1;
                }
                let mut list: Vec<_> = by.into_iter().collect();
                list.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
                top = json!(list.iter().take(6).map(|(n, (c, k))| json!({ "nome": n, "cpu": (c * 10.0).round() / 10.0, "n": k })).collect::<Vec<_>>());
            }
            if tick % 2 == 1 {
                vol = volume();
                mic = mic_in_use();
            }
            if tick % 10 == 1 {
                disks.refresh(true);
                disk_list = json!(disks
                    .iter()
                    .filter(|d| d.total_space() > 0 && !d.is_removable())
                    .map(|d| json!({ "nome": d.mount_point().to_string_lossy().trim_end_matches('\\'), "usado": mb(d.total_space() - d.available_space()), "total": mb(d.total_space()) }))
                    .collect::<Vec<_>>());
            }
            if tick % 5 == 1 {
                lat = ping(&mut addr);
            }
            let used = sys.used_memory();
            bus::send(
                "sys",
                json!({
                    "cpu": { "nome": cpu_name, "uso": sys.global_cpu_usage().round(), "nucleos": cores },
                    "gpu": gpu,
                    "ram": { "usada": mb(used), "total": mb(sys.total_memory()) },
                    "rede": { "desce": (rx as f64 / secs).round(), "sobe": (tx as f64 / secs).round(), "ping": lat },
                    "discos": disk_list,
                    "top": top,
                    "volume": vol,
                    "microfone": mic,
                    "ligado_ha": System::uptime().ok(),
                }),
                true,
            );
        }
    });
}
