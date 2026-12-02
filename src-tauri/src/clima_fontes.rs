//! The weather sources' answers read into one shape, and merged. No I/O here: `now` and the start of
//! the local day come in from the caller.

use serde_json::{json, Value};

pub const HOUR: i64 = 3_600_000;

/// One forecast. Daily-only sources (CPTEC, INMET) leave the "now" fields empty.
pub struct Reading {
    pub fonte: &'static str,
    pub agora: Option<f64>,
    pub sensacao: Option<f64>,
    pub umidade: Option<f64>,
    pub vento: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub cond: Option<&'static str>,
    pub dia: bool,
    pub chuva_mm: Option<f64>,
    pub prob: Option<f64>,
    pub horas: Vec<(i64, f64, f64)>,
}

impl Reading {
    pub fn copy(&self) -> Self {
        Reading { horas: self.horas.clone(), ..*self }
    }

    fn daily(fonte: &'static str, min: f64, max: f64) -> Self {
        Reading { fonte, agora: None, sensacao: None, umidade: None, vento: None, min: Some(min), max: Some(max), cond: None, dia: true, chuva_mm: None, prob: None, horas: Vec::new() }
    }
}

/// What was measured nearby (the airport's METAR).
pub struct Measured {
    pub estacao: String,
    pub km: f64,
    pub temp: f64,
    pub umidade: Option<f64>,
    pub vento: Option<f64>,
    pub chuva: Option<f64>,
    pub em: i64,
}

pub struct Alert {
    pub evento: String,
    pub grau: String,
    pub ate: Option<i64>,
    pub texto: String,
}

#[derive(Clone, Copy)]
pub struct Clock {
    pub now: i64,
    pub day: i64,
}

impl Clock {
    fn today(self) -> (i64, i64) {
        (self.day, self.day + 24 * HOUR)
    }
    fn next3(self, t: i64) -> bool {
        t + HOUR > self.now && t < self.now + 3 * HOUR
    }
}

fn min_max(clock: Clock, points: impl Iterator<Item = (i64, f64)>) -> Option<(f64, f64)> {
    let (a, b) = clock.today();
    points.filter(|(t, _)| *t >= a && *t < b).fold(None, |acc, (_, v)| Some(acc.map_or((v, v), |(lo, hi): (f64, f64)| (lo.min(v), hi.max(v)))))
}

// ---------------------------------------------------------------- dates

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// "2026-11-25T12:00:00Z" (or with "-03:00", or a space instead of T) → ms.
pub fn iso_ms(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d, hh, mi) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13).unwrap_or(0), n(14..16).unwrap_or(0));
    let mut ms = ((days_from_civil(y, m, d) * 24 + hh) * 60 + mi) * 60_000;
    let tail = s.get(19..).unwrap_or("");
    if let Some(i) = tail.find(['+', '-']) {
        let sign = if tail[i..].starts_with('-') { -1 } else { 1 };
        let oh = tail.get(i + 1..i + 3).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        let om = tail.get(i + 4..i + 6).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        ms -= sign * (oh * 60 + om) * 60_000;
    }
    Some(ms)
}

/// ms → "2026-11-25" (UTC).
pub fn ymd(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

// ---------------------------------------------------------------- tiny XML

fn unescape(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")).unwrap_or(s);
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&apos;", "'").replace("&amp;", "&")
}

/// Inner text of every <name …>…</name>, in order (no nesting of the same name).
pub fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let after = &rest[i + open.len()..];
        if !after.starts_with(['>', ' ', '\n', '\t', '\r']) {
            rest = after;
            continue;
        }
        let Some(gt) = after.find('>') else { break };
        let body = &after[gt + 1..];
        let Some(end) = body.find(&close) else { break };
        out.push(&body[..end]);
        rest = &body[end + close.len()..];
    }
    out
}

pub fn tag(xml: &str, name: &str) -> Option<String> {
    tags(xml, name).first().map(|s| unescape(s))
}

fn html_text(s: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in unescape(s).chars() {
        match c {
            '<' => inside = true,
            '>' => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- Open-Meteo (ECMWF, GFS, ICON)

fn wmo(code: i64) -> &'static str {
    match code {
        0 | 1 => "sol",
        2 => "parcial",
        3 => "nublado",
        45 | 48 => "neblina",
        95..=99 => "tempestade",
        51..=86 => "chuva",
        _ => "nublado",
    }
}

pub fn open_meteo_url(lat: f64, lon: f64, model: &str) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}&models={model}\
         &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,is_day,wind_speed_10m\
         &hourly=temperature_2m,precipitation,precipitation_probability&forecast_days=2&timeformat=unixtime&timezone=auto"
    )
}

pub fn open_meteo(v: &Value, fonte: &'static str, clock: Clock) -> Option<Reading> {
    let cur = &v["current"];
    let h = &v["hourly"];
    let times: Vec<i64> = h["time"].as_array()?.iter().filter_map(|t| t.as_i64().map(|s| s * 1000)).collect();
    let col = |k: &str| -> Vec<Option<f64>> { h[k].as_array().map(|a| a.iter().map(Value::as_f64).collect()).unwrap_or_default() };
    let (temp, mm, prob) = (col("temperature_2m"), col("precipitation"), col("precipitation_probability"));
    let at = |i: usize, c: &Vec<Option<f64>>| c.get(i).copied().flatten();
    let next3 = || times.iter().enumerate().filter(|(_, t)| clock.next3(**t)).map(|(i, _)| i);
    let (min, max) = min_max(clock, times.iter().enumerate().filter_map(|(i, t)| at(i, &temp).map(|v| (*t, v))))?;
    Some(Reading {
        fonte,
        agora: Some(cur["temperature_2m"].as_f64()?),
        sensacao: cur["apparent_temperature"].as_f64(),
        umidade: cur["relative_humidity_2m"].as_f64(),
        vento: cur["wind_speed_10m"].as_f64(),
        min: Some(min),
        max: Some(max),
        cond: Some(wmo(cur["weather_code"].as_i64()?)),
        dia: cur["is_day"].as_i64() != Some(0),
        chuva_mm: Some(next3().filter_map(|i| at(i, &mm)).sum()),
        prob: next3().filter_map(|i| at(i, &prob)).reduce(f64::max),
        horas: times.iter().enumerate().filter_map(|(i, t)| Some((*t, at(i, &temp)?, at(i, &mm).unwrap_or(0.0)))).collect(),
    })
}

pub fn week_url(lat: f64, lon: f64) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.4}&longitude={lon:.4}\
         &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset&forecast_days=7&timeformat=unixtime&timezone=auto"
    )
}

/// The next 7 days and today's sunrise and sunset.
pub fn week(v: &Value) -> Option<Value> {
    let d = &v["daily"];
    let col = |k: &str| -> Vec<Value> { d[k].as_array().cloned().unwrap_or_default() };
    let (time, code, max, min, rain, rise, set) = (col("time"), col("weather_code"), col("temperature_2m_max"), col("temperature_2m_min"), col("precipitation_probability_max"), col("sunrise"), col("sunset"));
    let dias: Vec<Value> = time
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            Some(json!({
                "t": t.as_i64()? * 1000,
                "cond": code.get(i).and_then(Value::as_i64).map(wmo),
                "max": max.get(i).and_then(Value::as_f64).map(f64::round),
                "min": min.get(i).and_then(Value::as_f64).map(f64::round),
                "chuva": rain.get(i).and_then(Value::as_f64),
            }))
        })
        .collect();
    if dias.is_empty() {
        return None;
    }
    let ms = |c: &Vec<Value>| c.first().and_then(Value::as_i64).map(|s| s * 1000);
    Some(json!({ "dias": dias, "sol": { "nascer": ms(&rise), "por": ms(&set) } }))
}

pub fn air_url(lat: f64, lon: f64) -> String {
    format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.4}&longitude={lon:.4}&current=us_aqi,pm2_5,pm10,ozone,nitrogen_dioxide&timezone=auto")
}

/// Air quality now (US AQI scale, with the main pollutants).
pub fn air(v: &Value) -> Option<Value> {
    let c = &v["current"];
    let aqi = c["us_aqi"].as_f64()?.round();
    let nivel = match aqi as i64 {
        ..=50 => "Boa",
        51..=100 => "Moderada",
        101..=150 => "Ruim para sensíveis",
        151..=200 => "Ruim",
        201..=300 => "Muito ruim",
        _ => "Péssima",
    };
    let r = |k: &str| c[k].as_f64().map(f64::round);
    Some(json!({ "aqi": aqi, "nivel": nivel, "pm25": r("pm2_5"), "pm10": r("pm10"), "o3": r("ozone"), "no2": r("nitrogen_dioxide") }))
}

fn num(x: &Value) -> Option<f64> {
    x.as_f64().or_else(|| x.as_str().and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok()))
}

// ---------------------------------------------------------------- CPTEC/INPE (daily)

pub fn cptec_url(lat: f64, lon: f64) -> String {
    format!("http://servicos.cptec.inpe.br/XML/cidade/7dias/{lat:.2}/{lon:.2}/previsaoLatLon.xml")
}

/// Today's minimum and maximum from the 7-day XML.
pub fn cptec(xml: &str, today: &str) -> Option<Reading> {
    let days = tags(xml, "previsao");
    let day = days.iter().find(|d| tag(d, "dia").as_deref() == Some(today)).or(days.first())?;
    let n = |k: &str| tag(day, k).and_then(|s| s.trim().replace(',', ".").parse::<f64>().ok());
    Some(Reading::daily("CPTEC/INPE", n("minima")?, n("maxima")?))
}

// ---------------------------------------------------------------- INMET forecast per town

/// IBGE state code (UF) from the state's name as the geocoders write it.
pub fn uf(state: &str) -> Option<&'static str> {
    let s = plain_lower(state);
    const UFS: [(&str, &str); 27] = [
        ("acre", "AC"), ("alagoas", "AL"), ("amapa", "AP"), ("amazonas", "AM"), ("bahia", "BA"), ("ceara", "CE"), ("distrito federal", "DF"), ("espirito santo", "ES"),
        ("goias", "GO"), ("maranhao", "MA"), ("mato grosso do sul", "MS"), ("mato grosso", "MT"), ("minas gerais", "MG"), ("para", "PA"), ("paraiba", "PB"),
        ("parana", "PR"), ("pernambuco", "PE"), ("piaui", "PI"), ("rio de janeiro", "RJ"), ("rio grande do norte", "RN"), ("rio grande do sul", "RS"),
        ("rondonia", "RO"), ("roraima", "RR"), ("santa catarina", "SC"), ("sao paulo", "SP"), ("sergipe", "SE"), ("tocantins", "TO"),
    ];
    UFS.iter().find(|(n, _)| s == *n).map(|(_, u)| *u)
}

/// Lowercase without accents, for matching place names.
pub fn plain_lower(s: &str) -> String {
    s.trim()
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'î' | 'ì' | 'ï' => 'i',
            'ó' | 'ô' | 'õ' | 'ò' | 'ö' => 'o',
            'ú' | 'û' | 'ù' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// IBGE code of `city` in the list from servicodados.ibge.gov.br /localidades/estados/{UF}/municipios.
pub fn ibge_code(list: &Value, city: &str) -> Option<String> {
    let want = plain_lower(city);
    list.as_array()?.iter().find(|m| m["nome"].as_str().is_some_and(|n| plain_lower(n) == want)).and_then(|m| m["id"].as_i64().map(|i| i.to_string()).or_else(|| m["id"].as_str().map(str::to_string)))
}

/// Condition from INMET's Portuguese summary ("Muitas nuvens com pancadas de chuva e trovoadas").
fn cond_pt(t: &str) -> Option<&'static str> {
    let t = plain_lower(t);
    Some(if t.contains("trovoad") || t.contains("tempestade") {
        "tempestade"
    } else if t.contains("chuv") || t.contains("pancada") || t.contains("garoa") {
        "chuva"
    } else if t.contains("nevoeiro") || t.contains("neblina") {
        "neblina"
    } else if t.contains("encoberto") || t.contains("muitas nuvens") || t.contains("nublado") {
        "nublado"
    } else if t.contains("poucas nuvens") || t.contains("parcialmente") || t.contains("algumas nuvens") {
        "parcial"
    } else if t.contains("claro") || t.contains("sol") || t.contains("limpo") {
        "sol"
    } else {
        return None;
    })
}

/// Today's minimum, maximum and condition from apiprevmet3.inmet.gov.br/previsao/{IBGE}. The first
/// days come split into manha / tarde / noite; later days are one block.
pub fn inmet_forecast(v: &Value, code: &str, today_dmy: &str, hour: i64) -> Option<Reading> {
    let days = v.get(code)?.as_object()?;
    let day = days.get(today_dmy).or_else(|| days.values().next())?;
    let parts: Vec<&Value> = ["manha", "tarde", "noite"].iter().filter_map(|p| day.get(*p)).collect();
    let parts = if parts.is_empty() { vec![day] } else { parts };
    let max = parts.iter().filter_map(|p| num(&p["temp_max"])).reduce(f64::max)?;
    let min = parts.iter().filter_map(|p| num(&p["temp_min"])).reduce(f64::min)?;
    let now_part = match hour {
        0..=11 => "manha",
        12..=17 => "tarde",
        _ => "noite",
    };
    let summary = day.get(now_part).or(parts.first().copied()).and_then(|p| p["resumo"].as_str()).unwrap_or("");
    let mut r = Reading::daily("INMET previsão", min, max);
    r.cond = cond_pt(summary);
    Some(r)
}

/// Fallback when aviationweather.gov is out of reach: the airport's last raw METAR from NOAA's
/// gateway (tgftp .../metar/stations/{ICAO}.TXT: a date line, then the report).
pub fn metar_raw(txt: &str, icao: &str, name: &str, d: f64, clock: Clock) -> Option<Measured> {
    let mut lines = txt.lines();
    let when = lines.next()?.trim();
    let report = lines.next()?.trim();
    let (date, time) = when.split_once(' ')?;
    let em = iso_ms(&format!("{}T{}:00Z", date.replace('/', "-"), time))?;
    if clock.now - em > 2 * HOUR {
        return None;
    }
    let words: Vec<&str> = report.split_whitespace().collect();
    let tv = |x: &str| x.strip_prefix('M').map_or_else(|| x.parse::<f64>().ok(), |n| n.parse::<f64>().ok().map(|v| -v));
    let (temp, dew) = words.iter().find_map(|w| {
        let (a, b) = w.split_once('/')?;
        (a.len() >= 2 && a.len() <= 3 && b.len() >= 2 && b.len() <= 3 && !w.contains("SM")).then(|| (tv(a), tv(b))).and_then(|(t, d)| Some((t?, d)))
    })?;
    let wind = words.iter().find(|w| w.ends_with("KT")).and_then(|w| w.get(3..5)).and_then(|s| s.parse::<f64>().ok());
    Some(Measured {
        estacao: format!("aeroporto {name} ({icao})"),
        km: d,
        temp,
        umidade: dew.map(|dw| humidity(temp, dw).round()),
        vento: wind.map(|kt| (kt * 1.852).round()),
        chuva: None,
        em,
    })
}

/// Airports with METAR around Paraná and its neighbours, for the fallback (ICAO, name, lat, lon).
pub const AIRPORTS: [(&str, &str, f64, f64); 12] = [
    ("SBMG", "Maringá", -23.479, -52.012),
    ("SBLO", "Londrina", -23.334, -51.130),
    ("SBCA", "Cascavel", -25.000, -53.501),
    ("SBFI", "Foz do Iguaçu", -25.596, -54.487),
    ("SBCT", "Curitiba", -25.528, -49.176),
    ("SBBI", "Curitiba Bacacheri", -25.405, -49.232),
    ("SBPG", "Ponta Grossa", -25.185, -50.144),
    ("SBGU", "Guarapuava", -25.388, -51.524),
    ("SBTD", "Toledo", -24.686, -53.698),
    ("SBUM", "Umuarama", -23.799, -53.314),
    ("SBDN", "Presidente Prudente", -22.175, -51.425),
    ("SBAU", "Araçatuba", -21.141, -50.425),
];

// ---------------------------------------------------------------- airport (METAR)

pub fn km(a: (f64, f64), b: (f64, f64)) -> f64 {
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let (dla, dlo) = ((b.0 - a.0).to_radians(), (b.1 - a.1).to_radians());
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    6371.0 * 2.0 * h.sqrt().asin()
}

/// Automatic stations that are working, from apitempo /estacoes/T.
fn humidity(t: f64, dew: f64) -> f64 {
    let g = |x: f64| (17.62 * x) / (243.12 + x);
    (100.0 * (g(dew) - g(t)).exp()).clamp(0.0, 100.0)
}

/// Nearest fresh airport observation (METAR) within `max_km`, from aviationweather.gov
/// `/api/data/metar?bbox=...&format=json`. Airports measure every hour, at the airport itself.
pub fn metar(v: &Value, at: (f64, f64), max_km: f64, clock: Clock) -> Option<Measured> {
    v.as_array()?
        .iter()
        .filter_map(|o| {
            let temp = num(&o["temp"])?;
            let em = o["obsTime"].as_i64()? * 1000;
            let d = km(at, (num(&o["lat"])?, num(&o["lon"])?));
            (d <= max_km && clock.now - em < 2 * HOUR).then_some((o, temp, em, d))
        })
        .min_by(|a, b| a.3.total_cmp(&b.3))
        .map(|(o, temp, em, d)| {
            let icao = o["icaoId"].as_str().unwrap_or("?");
            let name = o["name"].as_str().unwrap_or("").split(',').next().unwrap_or("").trim().replace(" Arpt", "").replace(" Intl", "");
            Measured {
                estacao: if name.is_empty() { format!("aeroporto {icao}") } else { format!("aeroporto {name} ({icao})") },
                km: d,
                temp,
                umidade: num(&o["dewp"]).map(|dew| humidity(temp, dew).round()),
                vento: num(&o["wspd"]).map(|kt| (kt * 1.852).round()),
                chuva: None,
                em,
            }
        })
}

// ---------------------------------------------------------------- INMET warnings (CAP)

/// Links of the warnings in the INMET RSS feed.
pub fn rss_links(xml: &str) -> Vec<String> {
    tags(xml, "item").iter().filter_map(|i| tag(i, "link").or_else(|| tag(i, "guid"))).filter(|l| l.starts_with("http")).collect()
}

fn inside(poly: &[(f64, f64)], p: (f64, f64)) -> bool {
    let mut c = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 {
            c = !c;
        }
    }
    c
}

/// A CAP warning that covers this point (by polygon, or by the city name in the area text) and is still on.
pub fn cap_alert(xml: &str, at: (f64, f64), city: &str, now: i64) -> Option<Alert> {
    let info = tags(xml, "info").into_iter().next().unwrap_or(xml);
    let ate = tag(info, "expires").and_then(|s| iso_ms(&s));
    if ate.is_some_and(|t| t < now) {
        return None;
    }
    let areas = tags(info, "area");
    let by_polygon = areas.iter().flat_map(|a| tags(a, "polygon")).any(|p| {
        let pts: Vec<(f64, f64)> = p.split_whitespace().filter_map(|pair| {
            let (la, lo) = pair.split_once(',')?;
            Some((la.trim().parse().ok()?, lo.trim().parse().ok()?))
        }).collect();
        pts.len() >= 3 && inside(&pts, at)
    });
    let fold = |s: &str| s.to_lowercase();
    let by_name = !city.is_empty() && areas.iter().any(|a| tag(a, "areaDesc").is_some_and(|d| fold(&d).contains(&fold(city))));
    if !by_polygon && !by_name {
        return None;
    }
    let grau = match tag(info, "severity").unwrap_or_default().as_str() {
        "Extreme" => "Grande perigo",
        "Severe" => "Perigo",
        _ => "Perigo potencial",
    };
    Some(Alert {
        evento: tag(info, "event").unwrap_or_else(|| "Aviso".into()),
        grau: grau.into(),
        ate,
        texto: tag(info, "description").map(|d| html_text(&d)).unwrap_or_default(),
    })
}

// ---------------------------------------------------------------- merge

pub fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let m = v.len() / 2;
    Some(if v.len().is_multiple_of(2) { (v[m - 1] + v[m]) / 2.0 } else { v[m] })
}

const SEVERITY: [&str; 6] = ["sol", "parcial", "nublado", "neblina", "chuva", "tempestade"];

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Everything the phone shows except where it is and the status of each source (the caller adds those).
pub fn merge(all: &[Reading], measured: Option<&Measured>, alerts: &[Alert], clock: Clock) -> Value {
    let med = |f: &dyn Fn(&Reading) -> Option<f64>| median(all.iter().filter_map(f).collect());

    let mut votes = [0usize; SEVERITY.len()];
    for c in all.iter().filter_map(|r| r.cond) {
        if let Some(i) = SEVERITY.iter().position(|s| *s == c) {
            votes[i] += 1;
        }
    }
    let top = votes.iter().copied().max().unwrap_or(0);
    let cond = SEVERITY.iter().zip(votes).rev().find(|(_, n)| *n == top && top > 0).map_or("nublado", |(c, _)| *c);

    let rain: Vec<f64> = all.iter().filter_map(|r| r.chuva_mm).collect();
    let mut odds: Vec<f64> = all.iter().filter_map(|r| r.prob).collect();
    if !rain.is_empty() {
        odds.push(rain.iter().filter(|mm| **mm >= 0.2).count() as f64 / rain.len() as f64 * 100.0);
    }
    if measured.and_then(|m| m.chuva).is_some_and(|mm| mm >= 0.2) {
        odds.push(100.0);
    }
    let prob = if odds.is_empty() { 0.0 } else { (odds.iter().sum::<f64>() / odds.len() as f64).round() };

    let temps: Vec<f64> = all.iter().filter_map(|r| r.agora).collect();
    let spread = if temps.is_empty() { 0.0 } else { temps.iter().copied().fold(f64::MIN, f64::max) - temps.iter().copied().fold(f64::MAX, f64::min) };

    let forecast_now = med(&|r| r.agora);
    // The models are off by as much as the measurement says now; that error fades over the next hours.
    let bias = match (measured, forecast_now) {
        (Some(m), Some(f)) => m.temp - f,
        _ => 0.0,
    };
    let first = (clock.now / HOUR + 1) * HOUR;
    let horas: Vec<Value> = (0..12)
        .map(|k| first + k * HOUR)
        .filter_map(|t| {
            let at = |r: &Reading| r.horas.iter().find(|h| h.0 == t).copied();
            let temp = median(all.iter().filter_map(|r| at(r).map(|h| h.1)).collect())? + bias * (-((t - clock.now) as f64 / HOUR as f64) / 4.0).exp();
            let mm = median(all.iter().filter_map(|r| at(r).map(|h| h.2)).collect()).unwrap_or(0.0);
            Some(json!({ "t": t, "temp": round1(temp), "mm": round1(mm) }))
        })
        .collect();

    let now_temp = measured.map(|m| m.temp).or(forecast_now);
    let with_measured = |f: Option<f64>, m: Option<f64>| m.or(f).map(f64::round);
    let dia_votes: Vec<bool> = all.iter().filter(|r| r.agora.is_some()).map(|r| r.dia).collect();

    json!({
        "temp": now_temp.map(round1),
        "previsto": forecast_now.map(round1),
        "sensacao": med(&|r| r.sensacao).map(round1),
        "umidade": with_measured(med(&|r| r.umidade), measured.and_then(|m| m.umidade)),
        "vento": with_measured(med(&|r| r.vento), measured.and_then(|m| m.vento)),
        "min": med(&|r| r.min).map(|v| round1(now_temp.map_or(v, |t| v.min(t)))),
        "max": med(&|r| r.max).map(|v| round1(now_temp.map_or(v, |t| v.max(t)))),
        "cond": cond,
        "dia": dia_votes.is_empty() || dia_votes.iter().filter(|d| **d).count() * 2 >= dia_votes.len(),
        "chuva": prob,
        "mm": median(rain).map(round1),
        "diferenca": round1(spread),
        "horas": horas,
        "medido": measured.map(|m| json!({ "estacao": m.estacao, "km": m.km.round(), "temp": round1(m.temp), "em": m.em })),
        "alertas": alerts.iter().map(|a| json!({ "evento": a.evento, "grau": a.grau, "ate": a.ate, "texto": a.texto })).collect::<Vec<_>>(),
        "em": clock.now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(iso_ms("1970-01-02T00:00:00Z"), Some(86_400_000));
        assert_eq!(iso_ms("2026-11-25T12:00:00Z"), Some(1_795_608_000_000));
        assert_eq!(iso_ms("2026-11-25T09:00:00-03:00"), Some(1_795_608_000_000));
        assert_eq!(iso_ms("2026-11-25"), Some(1_795_564_800_000));
        assert_eq!(ymd(1_795_608_000_000), "2026-11-25");
        assert_eq!(ymd(951_782_400_000), "2000-02-29");
    }

    #[test]
    fn aeroporto() {
        let v: Value = serde_json::from_str(r#"[{"icaoId":"SBMG","name":"Maringa/Silvio Name Junior Arpt, PR, BR","lat":-23.479,"lon":-52.012,"obsTime":1796244000,"temp":22,"dewp":19,"wspd":6},{"icaoId":"SBLO","name":"Londrina Arpt, PR, BR","lat":-23.333,"lon":-51.13,"obsTime":1796244000,"temp":24,"dewp":18,"wspd":4}]"#).unwrap();
        let clock = Clock { now: 1_796_244_000_000 + 20 * 60_000, day: 0 };
        let m = metar(&v, (-23.42, -51.93), 40.0, clock).unwrap();
        assert_eq!(m.temp, 22.0);
        assert!(m.estacao.contains("SBMG") && m.estacao.contains("Maringa/Silvio Name Junior"));
        assert_eq!(m.umidade, Some(83.0));
        assert_eq!(m.vento, Some(11.0));
        assert!(metar(&v, (-23.42, -51.93), 40.0, Clock { now: clock.now + 3 * HOUR, day: 0 }).is_none());
    }

    #[test]
    fn inmet_previsao() {
        let v: Value = serde_json::from_str(r#"{"4115200":{"02/12/2026":{"manha":{"resumo":"Muitas nuvens com chuva","temp_max":"27","temp_min":"20"},"tarde":{"resumo":"Muitas nuvens com pancadas de chuva e trovoadas","temp_max":28,"temp_min":21},"noite":{"resumo":"Nublado","temp_max":24,"temp_min":19}},"03/12/2026":{"resumo":"Poucas nuvens","temp_max":30,"temp_min":19}}}"#).unwrap();
        let r = inmet_forecast(&v, "4115200", "02/12/2026", 16).unwrap();
        assert_eq!((r.min, r.max, r.cond), (Some(19.0), Some(28.0), Some("tempestade")));
        let r = inmet_forecast(&v, "4115200", "03/12/2026", 9).unwrap();
        assert_eq!((r.min, r.max, r.cond), (Some(19.0), Some(30.0), Some("parcial")));
        let l: Value = serde_json::from_str(r#"[{"id":4115101,"nome":"Mandaguari"},{"id":4115200,"nome":"Maringá"}]"#).unwrap();
        assert_eq!(ibge_code(&l, "Maringa").as_deref(), Some("4115200"));
        assert_eq!(uf("Paraná"), Some("PR"));
        assert_eq!(uf("Mato Grosso"), Some("MT"));
    }

    #[test]
    fn metar_texto() {
        let t = "2026/12/02 19:00\nSBMG 021900Z 34006KT 9999 -TSRA BKN030 FEW035CB 22/19 Q1012\n";
        let clock = Clock { now: iso_ms("2026-12-02T19:20:00Z").unwrap(), day: 0 };
        let m = metar_raw(t, "SBMG", "Maringá", 7.0, clock).unwrap();
        assert_eq!((m.temp, m.umidade, m.vento), (22.0, Some(83.0), Some(11.0)));
        assert!(metar_raw("2026/12/02 19:00\nSBMG 021900Z 00000KT CAVOK M02/M05 Q1030", "SBMG", "x", 1.0, clock).is_some_and(|m| m.temp == -2.0));
    }

    #[test]
    fn medians() {
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), Some(2.5));
    }

    #[test]
    fn xml() {
        let x = r#"<cidade><nome>Cidade</nome><previsao><dia>2026-11-24</dia><tempo>pn</tempo><maxima>30</maxima><minima>18</minima></previsao><previsao><dia>2026-11-25</dia><tempo>pt</tempo><maxima>29</maxima><minima>19</minima></previsao></cidade>"#;
        let r = cptec(x, "2026-11-25").unwrap();
        assert_eq!((r.min, r.max), (Some(19.0), Some(29.0)));
        assert_eq!(tag("<a><b x=\"1\"><![CDATA[oi &amp; tchau]]></b></a>", "b").as_deref(), Some("oi & tchau"));
        assert_eq!(tags("<item><link>a</link></item><items/><item><link>b</link></item>", "item").len(), 2);
    }

    #[test]
    fn week_and_air() {
        let v: Value = serde_json::from_str(r#"{"daily":{"time":[1795575600,1795662000],"weather_code":[61,2],"temperature_2m_max":[29.4,31.0],"temperature_2m_min":[18.6,19.2],"precipitation_probability_max":[80,10],"sunrise":[1795566000],"sunset":[1795614000]}}"#).unwrap();
        let w = week(&v).unwrap();
        assert_eq!(w["dias"][0]["cond"], "chuva");
        assert_eq!(w["dias"][1]["max"], 31.0);
        assert_eq!(w["sol"]["nascer"], 1795566000000i64);
        let a: Value = serde_json::from_str(r#"{"current":{"us_aqi":57,"pm2_5":12.4,"pm10":20.1,"ozone":60.2,"nitrogen_dioxide":8.0}}"#).unwrap();
        let q = air(&a).unwrap();
        assert_eq!((q["aqi"].as_f64(), q["nivel"].as_str()), (Some(57.0), Some("Moderada")));
    }

    #[test]
    fn warnings() {
        let cap = r#"<alert><info><event>Tempestade</event><severity>Severe</severity><expires>2099-01-01T00:00:00-03:00</expires><description>Chuva entre 30 e 60 mm/h.</description><area><areaDesc>Norte Pioneiro Paranaense</areaDesc><polygon>-23.0,-51.0 -23.0,-50.0 -24.0,-50.0 -24.0,-51.0 -23.0,-51.0</polygon></area></info></alert>"#;
        let a = cap_alert(cap, (-23.5, -50.5), "", 0).unwrap();
        assert_eq!((a.evento.as_str(), a.grau.as_str()), ("Tempestade", "Perigo"));
        assert!(cap_alert(cap, (-25.4, -49.3), "Curitiba", 0).is_none());
        assert!(cap_alert(cap, (-25.4, -49.3), "pioneiro", 0).is_some());
        assert!(cap_alert(cap.replace("2099", "2001").as_str(), (-23.5, -50.5), "", 1_000_000_000_000_000).is_none());
    }
}
