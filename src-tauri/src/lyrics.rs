//! Synced lyrics from lrclib.net (free, no key), same rules as the Ilha.

use reqwest::Client;
use serde_json::{json, Value};
use std::sync::OnceLock;

fn http() -> &'static Client {
    static C: OnceLock<Client> = OnceLock::new();
    C.get_or_init(|| Client::builder().user_agent("IlhaBox (github.com/BySzx)").timeout(std::time::Duration::from_secs(12)).build().unwrap_or_default())
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect::<String>().to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// True when a search result is really this song, not just the first hit for similar words.
fn same_song(v: &Value, artist: &str, title: &str, duration_s: u64) -> bool {
    let (t, a) = (plain(title), plain(artist));
    let (rt, ra) = (plain(v["trackName"].as_str().unwrap_or("")), plain(v["artistName"].as_str().unwrap_or("")));
    let close = |x: &str, y: &str| !x.is_empty() && !y.is_empty() && (x == y || x.contains(y) || y.contains(x));
    let length_ok = duration_s == 0 || v["duration"].as_f64().is_none_or(|d| (d - duration_s as f64).abs() <= 4.0);
    close(&t, &rt) && close(&a, &ra) && length_ok
}


enum Found {
    Synced(String),
    Plain(String),
    Nothing,
}

fn why(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "demorou demais".into()
    } else if e.is_connect() {
        "sem conexão (a rede pode estar bloqueando)".into()
    } else {
        e.to_string()
    }
}

/// JSON from a lyrics site; a block page (HTML) or an error status counts as unreachable.
async fn get_json(req: reqwest::RequestBuilder) -> Result<Option<Value>, String> {
    let r = req.send().await.map_err(|e| why(&e))?;
    if r.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !r.status().is_success() {
        return Err(format!("respondeu {}", r.status().as_u16()));
    }
    r.json::<Value>().await.map(Some).map_err(|_| "não veio uma resposta de letras (bloqueado?)".into())
}

async fn lrclib(artist: &str, title: &str, album: &str, duration_s: u64) -> Result<Found, String> {
    let mut q = vec![("artist_name", artist.to_string()), ("track_name", title.to_string())];
    if !album.is_empty() {
        q.push(("album_name", album.to_string()));
    }
    if duration_s > 0 {
        q.push(("duration", duration_s.to_string()));
    }
    let mut plain = None;
    if let Some(v) = get_json(http().get("https://lrclib.net/api/get").query(&q)).await? {
        if let Some(s) = v["syncedLyrics"].as_str().filter(|s| !s.is_empty()) {
            return Ok(Found::Synced(s.into()));
        }
        plain = v["plainLyrics"].as_str().filter(|s| !s.is_empty()).map(String::from);
    }
    for q in [vec![("artist_name", artist.to_string()), ("track_name", title.to_string())], vec![("q", format!("{artist} {title}"))]] {
        let list = get_json(http().get("https://lrclib.net/api/search").query(&q)).await?.unwrap_or(Value::Null);
        let hits: Vec<&Value> = list.as_array().map(|l| l.iter().filter(|v| same_song(v, artist, title, duration_s)).collect()).unwrap_or_default();
        if let Some(s) = hits.iter().find_map(|v| v["syncedLyrics"].as_str().filter(|s| !s.is_empty())) {
            return Ok(Found::Synced(s.into()));
        }
        plain = plain.or_else(|| hits.iter().find_map(|v| v["plainLyrics"].as_str().filter(|s| !s.is_empty()).map(String::from)));
    }
    Ok(plain.map_or(Found::Nothing, Found::Plain))
}

/// NetEase Cloud Music: synced lyrics for most western songs too, and usually not filtered as a
/// lyrics site. Its LRC opens with Chinese credit lines (作词 : …), which are dropped.
async fn netease(artist: &str, title: &str, duration_s: u64) -> Result<Found, String> {
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130 Safari/537.36";
    let search = http()
        .get("https://music.163.com/api/search/get/web")
        .header("Referer", "https://music.163.com/")
        .header("User-Agent", ua)
        .query(&[("s", format!("{artist} {title}")), ("type", "1".into()), ("limit", "10".into()), ("offset", "0".into())]);
    let Some(v) = get_json(search).await? else { return Ok(Found::Nothing) };
    let (t, a) = (plain(title), plain(artist));
    let close = |x: &str, y: &str| !x.is_empty() && !y.is_empty() && (x == y || x.contains(y) || y.contains(x));
    let id = v["result"]["songs"].as_array().and_then(|songs| {
        songs.iter().find(|s| {
            let name_ok = close(&t, &plain(s["name"].as_str().unwrap_or("")));
            let artist_ok = s["artists"].as_array().is_some_and(|l| l.iter().any(|x| close(&a, &plain(x["name"].as_str().unwrap_or("")))));
            let len_ok = duration_s == 0 || s["duration"].as_f64().is_none_or(|ms| (ms / 1000.0 - duration_s as f64).abs() <= 4.0);
            name_ok && artist_ok && len_ok
        })?["id"].as_i64()
    });
    let Some(id) = id else { return Ok(Found::Nothing) };
    let lyric = http()
        .get("https://music.163.com/api/song/lyric")
        .header("Referer", "https://music.163.com/")
        .header("User-Agent", ua)
        .query(&[("id", id.to_string()), ("lv", "1".into()), ("kv", "1".into()), ("tv", "-1".into())]);
    let Some(v) = get_json(lyric).await? else { return Ok(Found::Nothing) };
    let cjk = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    let lrc: Vec<&str> = v["lrc"]["lyric"]
        .as_str()
        .unwrap_or("")
        .lines()
        .filter(|l| {
            let text = l.rsplit(']').next().unwrap_or("");
            let credit = text.split([':', '：']).next().is_some_and(|head| head.chars().any(cjk)) && (text.contains(':') || text.contains('：'));
            !credit
        })
        .collect();
    Ok(if lrc.iter().any(|l| l.starts_with('[') && l.rsplit(']').next().is_some_and(|t| !t.trim().is_empty())) { Found::Synced(lrc.join("\n")) } else { Found::Nothing })
}

async fn lyrics_ovh(artist: &str, title: &str) -> Result<Found, String> {
    let url = reqwest::Url::parse("https://api.lyrics.ovh/v1/").and_then(|u| u.join(&format!("{}/{}", urlencoding(artist), urlencoding(title)))).map_err(|e| e.to_string())?;
    let v = get_json(http().get(url)).await?;
    Ok(v.and_then(|v| v["lyrics"].as_str().filter(|s| !s.trim().is_empty()).map(|s| Found::Plain(s.replace("\r\n", "\n")))).unwrap_or(Found::Nothing))
}

fn urlencoding(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Synced lyrics when any source has them (lrclib.net, then NetEase), else plain text (lrclib, then
/// lyrics.ovh). Err only when every source was unreachable, with what each said.
pub async fn lyrics(artist: &str, title: &str, album: &str, duration_s: u64) -> Result<Value, String> {
    // No artist = not a song (a WhatsApp voice note, a video): searching would grab random lyrics.
    if artist.trim().is_empty() || title.trim().is_empty() {
        return Ok(json!({}));
    }
    let mut errs = Vec::new();
    let mut plain_text = None;
    match lrclib(artist, title, album, duration_s).await {
        Ok(Found::Synced(s)) => return Ok(json!({ "synced": s, "fonte": "lrclib.net" })),
        Ok(Found::Plain(p)) => plain_text = Some((p, "lrclib.net")),
        Ok(Found::Nothing) => {}
        Err(e) => errs.push(format!("lrclib.net {e}")),
    }
    match netease(artist, title, duration_s).await {
        Ok(Found::Synced(s)) => return Ok(json!({ "synced": s, "fonte": "NetEase" })),
        Ok(_) => {}
        Err(e) => errs.push(format!("NetEase {e}")),
    }
    if plain_text.is_none() {
        match lyrics_ovh(artist, title).await {
            Ok(Found::Plain(p)) => plain_text = Some((p, "lyrics.ovh")),
            Ok(_) => {}
            Err(e) => errs.push(format!("lyrics.ovh {e}")),
        }
    }
    if let Some((p, fonte)) = plain_text {
        return Ok(json!({ "plain": p, "fonte": fonte }));
    }
    if errs.len() == 3 {
        crate::diag::log(&format!("letra: nenhuma fonte respondeu: {}", errs.join("; ")));
        return Err(format!("nenhum site de letras respondeu ({})", errs.join("; ")));
    }
    Ok(json!({}))
}
