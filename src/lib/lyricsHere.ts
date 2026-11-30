/**
 * lrclib.net straight from this device. The panel uses it when the PC's network blocks the site:
 * the phone may be on mobile data. Same matching rules as src-tauri/src/lyrics.rs.
 */
export type Letra = { synced?: string; plain?: string };

const plain = (s: string) =>
  s.toLowerCase().normalize("NFKD").replace(/[^\p{L}\p{N}\s]/gu, "").split(/\s+/).filter(Boolean).join(" ");
const close = (x: string, y: string) => !!x && !!y && (x === y || x.includes(y) || y.includes(x));

type Hit = { trackName?: string; artistName?: string; duration?: number; syncedLyrics?: string | null; plainLyrics?: string | null };

async function get(url: string): Promise<unknown> {
  const ctl = new AbortController();
  const t = setTimeout(() => ctl.abort(), 10_000);
  try {
    const r = await fetch(url, { signal: ctl.signal });
    return r.ok ? await r.json() : null;
  } finally {
    clearTimeout(t);
  }
}

export async function lyricsHere(artist: string, title: string, durationS: number): Promise<Letra | null> {
  const q = (p: Record<string, string>) => `https://lrclib.net/api/search?${new URLSearchParams(p)}`;
  const same = (h: Hit) =>
    close(plain(title), plain(h.trackName ?? "")) && close(plain(artist), plain(h.artistName ?? "")) && (!durationS || h.duration == null || Math.abs(h.duration - durationS) <= 4);
  let text: string | undefined;
  for (const url of [q({ artist_name: artist, track_name: title }), q({ q: `${artist} ${title}` })]) {
    const list = ((await get(url)) as Hit[] | null) ?? [];
    const hits = list.filter(same);
    const synced = hits.find((h) => h.syncedLyrics)?.syncedLyrics;
    if (synced) return { synced };
    text ??= hits.find((h) => h.plainLyrics)?.plainLyrics ?? undefined;
  }
  return text ? { plain: text } : {};
}
