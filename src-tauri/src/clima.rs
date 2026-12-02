//! Weather for the home screen. The same spot is read from five forecasts (ECMWF, NOAA GFS and DWD
//! ICON through Open-Meteo, plus the official Brazilian ones from CPTEC/INPE and INMET for the town)
//! and merged: medians for temperatures, the most common condition, and the chance of rain from the
//! sources' own odds plus how many see rain. "Now" comes from the nearest airport's hourly METAR
//! when there is a fresh one, and INMET warnings covering the spot are listed. The spot is the one set in Ajustes, or else Windows
//! location, or else the internet address.

use crate::clima_fontes::{self as fontes, Clock, Reading, HOUR};
use crate::{bus, config, diag, pc};
use parking_lot::Mutex;
use reqwest::Client;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const EVERY_MS: i64 = 15 * 60_000;
/// A round never takes longer than this; whatever did not answer is left out.
const ROUND_MAX: Duration = Duration::from_secs(90);

#[derive(Clone, PartialEq)]
struct Place {
    lat: f64,
    lon: f64,
    nome: String,
    origem: &'static str,
}

static KICK: Mutex<Option<Sender<()>>> = Mutex::new(None);
/// Scheduler state, for the watchdog, the phone ("última tentativa") and the diagnosis.
static BEAT: AtomicI64 = AtomicI64::new(0);
static LAST_TRY: AtomicI64 = AtomicI64::new(0);
static LAST_OK: AtomicI64 = AtomicI64::new(0);
static NEXT: AtomicI64 = AtomicI64::new(0);
static GEN: AtomicU64 = AtomicU64::new(0);
static LAST_ERR: Mutex<String> = Mutex::new(String::new());
static AUTO: Mutex<Option<(Place, i64)>> = Mutex::new(None);

fn new_client() -> Client {
    Client::builder()
        .user_agent(concat!("IlhaBox/", env!("CARGO_PKG_VERSION"), " https://github.com/BySzx/ilhabox-releases"))
        .timeout(Duration::from_secs(12))
        .build()
        .unwrap_or_default()
}

/// One client per round: its connections belong to that round's runtime and go away with it.
static CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn http() -> Client {
    CLIENT.lock().get_or_insert_with(new_client).clone()
}

async fn get(url: &str) -> Option<Value> {
    http().get(url).send().await.ok()?.error_for_status().ok()?.json().await.ok()
}

pub fn refresh() {
    if let Some(k) = KICK.lock().as_ref() {
        let _ = k.send(());
    }
}

static STEP: Mutex<&'static str> = Mutex::new("");
static SHOWN: AtomicBool = AtomicBool::new(false);

/// While nothing was shown yet, the phone sees which step is running instead of a bare "buscando".
fn step(s: &'static str) {
    *STEP.lock() = s;
    diag::log(&format!("clima: {s}"));
    if !SHOWN.load(Ordering::Relaxed) {
        bus::send("clima", json!({ "buscando": s }), true);
    }
}

static GOOD: Mutex<Option<Value>> = Mutex::new(None);
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Fresh weather: shown, and kept on disk so the next start (often before the network is up) opens with it.
fn show(v: Value) {
    SHOWN.store(true, Ordering::Relaxed);
    if let Some(f) = FILE.get() {
        let _ = std::fs::write(f, v.to_string());
    }
    *GOOD.lock() = Some(v.clone());
    LAST_ERR.lock().clear();
    bus::send("clima", with_try(v), true);
}

/// When the last attempt was and when the next one is, so a stale screen says it is still trying.
fn with_try(mut v: Value) -> Value {
    v["tentativa"] = json!({ "em": LAST_TRY.load(Ordering::Relaxed), "proxima": NEXT.load(Ordering::Relaxed) });
    v
}

/// Nothing new: the last good weather stays on screen with a note, instead of an error.
fn fail(msg: &str) {
    SHOWN.store(true, Ordering::Relaxed);
    diag::log(&format!("clima: {msg}"));
    *LAST_ERR.lock() = msg.to_string();
    let good = GOOD.lock().clone();
    match good {
        Some(mut v) => {
            v["falha"] = json!(msg);
            bus::send("clima", with_try(v), true);
        }
        None => bus::send("clima", json!({ "erro": msg }), true),
    }
}

/// Checks the wall clock every 30 s (a sleeping or locked PC doesn't stretch the 15 min) and runs
/// each round on its own small runtime with a hard time limit. A round with no answer (PC just
/// turned on, network not up yet) is retried in 30 s, 1, 2 and then every 5 min until one works.
/// A watchdog starts a new scheduler if the current one stops ticking for any reason.
pub fn spawn(dir: &Path) {
    let file = dir.join("clima.json");
    if let Some(v) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        LAST_OK.store(v["em"].as_i64().unwrap_or(0), Ordering::Relaxed);
        *GOOD.lock() = Some(v.clone());
        SHOWN.store(true, Ordering::Relaxed);
        bus::keep("clima", v);
    }
    let _ = FILE.set(file);
    start_scheduler();
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_secs(60));
        let quiet = pc::now_ms() - BEAT.load(Ordering::Relaxed);
        if quiet > ROUND_MAX.as_millis() as i64 + 90_000 {
            diag::log(&format!("clima: agendador parado há {} s (etapa: {}); começando outro", quiet / 1000, *STEP.lock()));
            start_scheduler();
        }
    });
}

fn start_scheduler() {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = channel();
    *KICK.lock() = Some(tx);
    BEAT.store(pc::now_ms(), Ordering::Relaxed);
    std::thread::spawn(move || scheduler(gen, rx));
}

fn scheduler(gen: u64, rx: Receiver<()>) {
    const RETRY_S: [i64; 4] = [30, 60, 120, 300];
    let mut due = 0i64;
    let mut misses = 0usize;
    let mut kicked = false;
    while GEN.load(Ordering::SeqCst) == gen {
        BEAT.store(pc::now_ms(), Ordering::Relaxed);
        if kicked || pc::now_ms() >= due {
            while rx.try_recv().is_ok() {}
            let started = pc::now_ms();
            LAST_TRY.store(started, Ordering::Relaxed);
            let ok = round();
            if GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            if ok {
                misses = 0;
                LAST_OK.store(started, Ordering::Relaxed);
                due = started + EVERY_MS;
            } else {
                due = pc::now_ms() + RETRY_S[misses.min(RETRY_S.len() - 1)] * 1000;
                misses += 1;
            }
            NEXT.store(due, Ordering::Relaxed);
            BEAT.store(pc::now_ms(), Ordering::Relaxed);
            if let Some(v) = GOOD.lock().clone() {
                let mut v = with_try(v);
                if !ok {
                    v["falha"] = json!(LAST_ERR.lock().clone());
                }
                bus::send("clima", v, true);
            }
        }
        kicked = match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(()) => true,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => false,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        };
    }
}

/// What the weather scheduler is doing, plus its recent lines from the journal.
pub fn diagnosis(dir: &Path) -> String {
    let now = pc::now_ms();
    let ago = |t: i64| if t <= 0 { "nunca".to_string() } else { format!("há {} min {} s", (now - t) / 60_000, (now - t) / 1000 % 60) };
    let next = NEXT.load(Ordering::Relaxed);
    let mut out = format!(
        "agendador nº {} · último sinal {} · etapa: {}\núltima tentativa {} · último sucesso {} · próxima em {}\núltimo erro: {}\n\n",
        GEN.load(Ordering::Relaxed),
        ago(BEAT.load(Ordering::Relaxed)),
        *STEP.lock(),
        ago(LAST_TRY.load(Ordering::Relaxed)),
        ago(LAST_OK.load(Ordering::Relaxed)),
        if next > now { format!("{} s", (next - now) / 1000) } else { "agora".into() },
        LAST_ERR.lock().as_str(),
    );
    let mut lines: Vec<String> = Vec::new();
    for f in ["diag.old.log", "diag.log"] {
        if let Ok(t) = std::fs::read_to_string(dir.join(f)) {
            lines.extend(t.lines().filter(|l| l.contains("clima")).map(str::to_string));
        }
    }
    let start = lines.len().saturating_sub(40);
    for l in &lines[start..] {
        let (ms, rest) = l.split_once(' ').unwrap_or(("", l));
        let when = ms.parse::<i64>().map(|t| format!("{:>4} min atrás", (now - t) / 60_000)).unwrap_or_default();
        out.push_str(&format!("{when} {}\n", rest.split_once(' ').map(|(_, r)| r).unwrap_or(rest)));
    }
    out
}

/// True when this round put fresh weather on screen.
fn round() -> bool {
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            diag::log(&format!("clima: sem runtime: {e}"));
            return false;
        }
    };
    *CLIENT.lock() = Some(new_client());
    let started = pc::now_ms();
    let result = rt.block_on(async { tokio::time::timeout(ROUND_MAX, run()).await });
    rt.shutdown_timeout(Duration::from_secs(2));
    *CLIENT.lock() = None;
    match result {
        Ok(ok) => ok,
        Err(_) => {
            let s = *STEP.lock();
            diag::log(&format!("clima: rodada cortada em {s} depois de {} s", (pc::now_ms() - started) / 1000));
            // The forecasts may already be on screen; only an empty round counts as a miss.
            let fresh = GOOD.lock().as_ref().and_then(|v| v["em"].as_i64()).is_some_and(|em| em >= started);
            if !fresh {
                fail(&format!("demorou demais ({s}); tentando de novo"));
            }
            fresh
        }
    }
}

async fn text(url: &str) -> Option<String> {
    let b = http().get(url).send().await.ok()?.error_for_status().ok()?.bytes().await.ok()?;
    // CPTEC answers in ISO-8859-1: any byte sequence that is not UTF-8 is read as Latin-1.
    Some(String::from_utf8(b.to_vec()).unwrap_or_else(|_| b.iter().map(|&c| c as char).collect()))
}

async fn run() -> bool {
    step("procurando sua localização");
    let Some(place) = place().await else {
        fail("não consegui achar sua localização (sem internet?); se continuar, escolha a cidade em Ajustes");
        return false;
    };
    step("lendo as previsões");
    let (lat, lon) = (place.lat, place.lon);
    let clock = Clock { now: pc::now_ms(), day: crate::watch::today_at(0) };

    let urls = [
        fontes::open_meteo_url(lat, lon, "ecmwf_ifs025"),
        fontes::open_meteo_url(lat, lon, "gfs_seamless"),
        fontes::open_meteo_url(lat, lon, "icon_seamless"),
    ];
    let jobs = urls.map(|u| tokio::spawn(async move { get(&u).await }));
    let metar_job = tokio::spawn(airport(lat, lon, clock));
    let alerts_job = tokio::spawn(alerts(lat, lon, city(&place), clock.now));
    let cptec_xml = text(&fontes::cptec_url(lat, lon)).await;
    let inmet_job = tokio::spawn(inmet_forecast(cptec_xml.clone(), place.clone(), clock));
    let (week_url, air_url) = (fontes::week_url(lat, lon), fontes::air_url(lat, lon));
    let week_job = tokio::spawn(async move { get(&week_url).await });
    let air_job = tokio::spawn(async move { get(&air_url).await });
    let mut answers = Vec::new();
    for j in jobs {
        answers.push(j.await.ok().flatten());
    }
    let read = |i: usize, f: &dyn Fn(&Value) -> Option<Reading>| answers[i].as_ref().and_then(f);
    let today = fontes::ymd(clock.day + 12 * HOUR);
    let cptec = cptec_xml.and_then(|x| fontes::cptec(&x, &today));
    let inmet = inmet_job.await.ok().flatten();
    let tried: Vec<(&str, Option<Reading>)> = vec![
        ("ECMWF", read(0, &|v| fontes::open_meteo(v, "ECMWF", clock))),
        ("NOAA GFS", read(1, &|v| fontes::open_meteo(v, "NOAA GFS", clock))),
        ("DWD ICON", read(2, &|v| fontes::open_meteo(v, "DWD ICON", clock))),
        ("CPTEC/INPE", cptec),
        ("INMET previsão", inmet),
    ];
    let all: Vec<Reading> = tried.iter().filter_map(|(_, r)| r.as_ref()).map(Reading::copy).collect();
    let mut status: Vec<Value> = tried
        .iter()
        .map(|(nome, r)| match r {
            Some(r) => json!({ "nome": nome, "ok": true, "temp": r.agora, "min": r.min, "max": r.max, "cond": r.cond }),
            None => json!({ "nome": nome, "ok": false }),
        })
        .collect();
    let week = week_job.await.ok().flatten().as_ref().and_then(fontes::week);
    let air = air_job.await.ok().flatten().as_ref().and_then(fontes::air);
    let publish = |measured: Option<&fontes::Measured>, alerts: &[fontes::Alert], status: &[Value]| {
        if all.iter().all(|r| r.agora.is_none()) && measured.is_none() {
            return false;
        }
        let mut out = fontes::merge(&all, measured, alerts, clock);
        if let Some(w) = &week {
            out["dias"] = w["dias"].clone();
            out["sol"] = w["sol"].clone();
        }
        out["ar"] = json!(air);
        out["local"] = json!(place.nome);
        out["origem"] = json!(place.origem);
        out["fontes"] = json!(status);
        show(out);
        true
    };
    let waiting = |nome: &str| json!({ "nome": nome, "ok": false, "esperando": true });
    let mut ok = publish(None, &[], &[status.clone(), vec![waiting("Aeroporto (METAR)"), waiting("INMET avisos")]].concat());

    step("lendo a medição do aeroporto");
    // A real measurement wins over the models for "now"; they only fill in what nobody measured.
    let measured = metar_job.await.ok().flatten();
    status.push(json!({ "nome": "Aeroporto (METAR)", "ok": measured.is_some(), "temp": measured.as_ref().map(|m| m.temp) }));
    ok |= publish(measured.as_ref(), &[], &[status.clone(), vec![waiting("INMET avisos")]].concat());

    step("lendo os avisos do INMET");
    let (alerts, alerts_ok) = alerts_job.await.unwrap_or((Vec::new(), false));
    status.push(json!({ "nome": "INMET avisos", "ok": alerts_ok }));
    ok |= publish(measured.as_ref(), &alerts, &status);
    diag::log(&format!("clima {} fontes={} medido={} avisos={}", place.nome, all.iter().map(|r| r.fonte).collect::<Vec<_>>().join(","), measured.is_some(), alerts.len()));
    if !ok {
        fail("nenhuma fonte de clima respondeu (sem internet?); tentando de novo");
    }
    ok
}

/// The town's name: first part of a place picked in the settings ("Maringá, Paraná, Brasil"),
/// last part of one found by location ("Zona 7, Maringá").
fn city(place: &Place) -> String {
    let parts: Vec<&str> = place.nome.split(',').map(str::trim).collect();
    let pick = if place.origem == "manual" { parts.first() } else { parts.last() };
    pick.copied().unwrap_or("").to_string()
}

// ---------------------------------------------------------------- airport (measured now)

/// Latest METAR of the nearest airport within 40 km: aviationweather.gov first, NOAA's raw
/// gateway as the second way in.
async fn airport(lat: f64, lon: f64, clock: Clock) -> Option<fontes::Measured> {
    let url = format!("https://aviationweather.gov/api/data/metar?bbox={:.3},{:.3},{:.3},{:.3}&format=json", lat - 0.4, lon - 0.4, lat + 0.4, lon + 0.4);
    if let Some(m) = get(&url).await.and_then(|v| fontes::metar(&v, (lat, lon), 40.0, clock)) {
        return Some(m);
    }
    let (icao, name, d) = fontes::AIRPORTS.iter().map(|(i, n, a, b)| (*i, *n, fontes::km((lat, lon), (*a, *b)))).filter(|x| x.2 <= 40.0).min_by(|a, b| a.2.total_cmp(&b.2))?;
    let txt = text(&format!("https://tgftp.nws.noaa.gov/data/observations/metar/stations/{icao}.TXT")).await?;
    fontes::metar_raw(&txt, icao, name, d, clock)
}

// ---------------------------------------------------------------- INMET

/// IBGE code of the town, found once: (state/town, code).
static IBGE: Mutex<Option<(String, String)>> = Mutex::new(None);

/// INMET's official forecast for the town (apiprevmet3, by IBGE code; no token needed). Town and
/// state come from CPTEC's answer, or else from the place picked in the settings.
async fn inmet_forecast(cptec_xml: Option<String>, place: Place, clock: Clock) -> Option<Reading> {
    let (town, uf) = match cptec_xml.as_deref().and_then(|x| Some((fontes::tag(x, "nome")?, fontes::tag(x, "uf")?))) {
        Some((n, u)) => (n.trim().to_string(), u.trim().to_uppercase()),
        None => {
            let parts: Vec<&str> = place.nome.split(',').map(str::trim).collect();
            (parts.first()?.to_string(), fontes::uf(parts.get(1)?)?.to_string())
        }
    };
    let key = format!("{uf}/{}", fontes::plain_lower(&town));
    let known = IBGE.lock().as_ref().filter(|(k, _)| *k == key).map(|(_, c)| c.clone());
    let code = match known {
        Some(c) => c,
        None => {
            let list = get(&format!("https://servicodados.ibge.gov.br/api/v1/localidades/estados/{uf}/municipios")).await?;
            let c = fontes::ibge_code(&list, &town)?;
            *IBGE.lock() = Some((key, c.clone()));
            c
        }
    };
    let v = get(&format!("https://apiprevmet3.inmet.gov.br/previsao/{code}")).await?;
    let day = fontes::ymd(clock.day + 12 * HOUR);
    let dmy = format!("{}/{}/{}", day.get(8..10)?, day.get(5..7)?, day.get(0..4)?);
    fontes::inmet_forecast(&v, &code, &dmy, (clock.now - clock.day) / HOUR)
}

static CAPS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// INMET warnings in force here. The CAP files never change, so each is downloaded once; new ones
/// come 8 at a time, at most 48 per round and for at most 40 s, so a slow server never holds the rest.
async fn alerts(lat: f64, lon: f64, city: String, now: i64) -> (Vec<fontes::Alert>, bool) {
    let Some(rss) = text("https://apiprevmet3.inmet.gov.br/avisos/rss").await else { return (Vec::new(), false) };
    let links = fontes::rss_links(&rss);
    let missing: Vec<String> = links.iter().filter(|l| !CAPS.lock().iter().any(|(c, _)| c == *l)).take(48).cloned().collect();
    let started = pc::now_ms();
    for chunk in missing.chunks(8) {
        if pc::now_ms() - started > 40_000 {
            break;
        }
        let jobs: Vec<_> = chunk.iter().cloned().map(|l| tokio::spawn(async move { (text(&l).await, l) })).collect();
        for j in jobs {
            if let Ok((Some(x), l)) = j.await {
                CAPS.lock().push((l, x));
            }
        }
    }
    CAPS.lock().retain(|(l, _)| links.contains(l));
    let out = CAPS.lock().iter().filter_map(|(_, cap)| fontes::cap_alert(cap, (lat, lon), &city, now)).collect();
    (out, true)
}

// ---------------------------------------------------------------- location

async fn place() -> Option<Place> {
    let c = config::get();
    if let (Some(lat), Some(lon)) = (c.clima_lat, c.clima_lon) {
        return Some(Place { lat, lon, nome: c.clima_nome.clone(), origem: "manual" });
    }
    if let Some((p, at)) = AUTO.lock().clone() {
        if pc::now_ms() - at < 6 * HOUR {
            return Some(p);
        }
    }
    let p = match windows_location() {
        Some((lat, lon)) => Some(Place { lat, lon, nome: place_name(lat, lon).await.unwrap_or_default(), origem: "windows" }),
        None => ip_location().await,
    }?;
    *AUTO.lock() = Some((p.clone(), pc::now_ms()));
    Some(p)
}

/// Windows location service (Wi-Fi based, neighbourhood-level). Off or denied → None.
#[cfg(windows)]
fn windows_location() -> Option<(f64, f64)> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let read = || -> windows::core::Result<(f64, f64)> {
            use windows::Devices::Geolocation::Geolocator;
            let p = Geolocator::new()?.GetGeopositionAsync()?.join()?.Coordinate()?.Point()?.Position()?;
            Ok((p.Latitude, p.Longitude))
        };
        let _ = tx.send(read());
    });
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(p)) => Some(p),
        Ok(Err(e)) => {
            diag::log(&format!("localizacao do windows indisponivel: {e}"));
            None
        }
        Err(_) => None,
    }
}

#[cfg(not(windows))]
fn windows_location() -> Option<(f64, f64)> {
    None
}

async fn ip_location() -> Option<Place> {
    let v = get("https://ipwho.is/").await?;
    let (lat, lon) = (v["latitude"].as_f64()?, v["longitude"].as_f64()?);
    Some(Place { lat, lon, nome: v["city"].as_str().unwrap_or("").into(), origem: "internet" })
}

async fn place_name(lat: f64, lon: f64) -> Option<String> {
    let v = get(&format!("https://nominatim.openstreetmap.org/reverse?lat={lat:.4}&lon={lon:.4}&format=json&zoom=14&accept-language=pt-BR")).await?;
    let a = &v["address"];
    let bairro = ["suburb", "neighbourhood", "quarter"].iter().find_map(|k| a[k].as_str());
    let cidade = ["city", "town", "village", "municipality"].iter().find_map(|k| a[k].as_str());
    match (bairro, cidade) {
        (Some(b), Some(c)) => Some(format!("{b}, {c}")),
        (None, Some(c)) => Some(c.into()),
        (Some(b), None) => Some(b.into()),
        _ => None,
    }
}

/// City search for the settings (Open-Meteo geocoding).
pub fn search(text: &str) -> Result<Value, String> {
    let url = reqwest::Url::parse_with_params("https://geocoding-api.open-meteo.com/v1/search", &[("name", text), ("count", "6"), ("language", "pt")]).map_err(|e| e.to_string())?;
    let client = new_client();
    let v: Value = tauri::async_runtime::block_on(async { client.get(url.as_str()).send().await.ok()?.error_for_status().ok()?.json().await.ok() }).ok_or("busca de cidade sem resposta")?;
    let list: Vec<Value> = v["results"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|r| {
                    let parts: Vec<&str> = ["name", "admin1", "country"].iter().filter_map(|k| r[k].as_str()).collect();
                    json!({ "nome": parts.join(", "), "lat": r["latitude"], "lon": r["longitude"] })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(json!(list))
}

