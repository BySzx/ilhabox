import { Check, ChevronLeft, ChevronRight, Music2, Pause, Play, SkipBack, SkipForward, SlidersHorizontal, Volume2, VolumeX, X } from "lucide-solid";
import { createEffect, createMemo, createSignal, For, on, onCleanup, onMount, Show, type JSX } from "solid-js";
import { cmd, onViz } from "../../lib/api";
import { lineAt } from "../../lib/lrc";
import { art, artColor, control, lyrics, lyricsDetail, lyricsNote, media, position, setMedia, sys } from "../../lib/state";
import { feedback } from "../ui";
import { hueOf, STYLES } from "../viz";

const mmss = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

const VIEWS = ["letra", "visual", "mixer"] as const;
type View = (typeof VIEWS)[number];
const NAMES: Record<View, string> = { letra: "Letra", visual: "Visualizador", mixer: "Mixer" };

const saved = (): View => {
  try {
    const v = localStorage.getItem("musica-vista") as View | null;
    return v && VIEWS.includes(v) ? v : "letra";
  } catch {
    return "letra";
  }
};

/** Where a tap landed along a bar, 0–100. */
const along = (ev: MouseEvent) => {
  const r = (ev.currentTarget as HTMLElement).getBoundingClientRect();
  return Math.round(Math.max(0, Math.min(1, (ev.clientX - r.left) / r.width)) * 100);
};

function Letra(): JSX.Element {
  let box!: HTMLDivElement;
  const synced = createMemo(() => lyrics().some((l) => l.t >= 0));
  const idx = createMemo(() => (synced() ? lineAt(lyrics(), position() + 250) : -1));

  createEffect(
    on(idx, (i) => {
      if (!synced()) return;
      const el = box?.children[Math.max(0, i)] as HTMLElement | undefined;
      if (el) box.scrollTo({ top: el.offsetTop - box.clientHeight / 2 + el.clientHeight / 2, behavior: "smooth" });
    }),
  );

  return (
    <Show when={media.active} fallback={<div class="side-empty dim">Nada tocando</div>}>
      <Show
        when={lyrics().length}
        fallback={
          <div class="side-empty">
            <span class="dim">{lyricsNote() || "Buscando a letra…"}</span>
            <Show when={lyricsDetail()}>
              <small class="lyrics-why">{lyricsDetail()}</small>
            </Show>
          </div>
        }
      >
        <div class="lyrics" classList={{ plain: !synced() }} ref={box}>
          <For each={lyrics()}>{(l, i) => <p classList={{ on: i() === idx(), past: i() < idx() }}>{l.text || "♪"}</p>}</For>
        </div>
      </Show>
    </Show>
  );
}

const store = {
  get<T>(k: string, fallback: T): T {
    try {
      const v = localStorage.getItem(k);
      return v == null ? fallback : (JSON.parse(v) as T);
    } catch {
      return fallback;
    }
  },
  set(k: string, v: unknown) {
    try {
      localStorage.setItem(k, JSON.stringify(v));
    } catch {
      /* ignore */
    }
  },
};

const AUTO = [
  { v: 0, nome: "Não" },
  { v: 20, nome: "20 s" },
  { v: 60, nome: "1 min" },
  { v: 180, nome: "3 min" },
  { v: -1, nome: "A cada música" },
];

function Visualizador(): JSX.Element {
  let canvas!: HTMLCanvasElement;
  const [erro, setErro] = createSignal("");
  const ids = STYLES.map((x) => x.id);
  const [enabled, setEnabled] = createSignal<string[]>(store.get<string[]>("viz-lista", ids).filter((id) => ids.includes(id)));
  const [current, setCurrent] = createSignal<string>(((): string => {
    const id = store.get<string>("viz-estilo-id", "horizonte");
    return ids.includes(id) ? id : "horizonte";
  })());
  const [auto, setAuto] = createSignal(store.get<number>("viz-auto", 0));
  const [shuffle, setShuffle] = createSignal(store.get<boolean>("viz-aleatorio", false));
  const [menu, setMenu] = createSignal(false);
  const [chip, setChip] = createSignal(true);
  let chipTimer = window.setTimeout(() => setChip(false), 2200);
  const style = () => STYLES.find((x) => x.id === current()) ?? STYLES[0];
  let draw = style().make();
  let target: number[] = [];
  let wave: number[] = [];
  const shown: number[] = [];
  const peaks: number[] = [];
  let last = 0;
  let avgBass = 0.3;
  let lastBeat = 0;
  let img: HTMLImageElement | null = null;

  createEffect(() => {
    const src = art();
    if (!src) return void (img = null);
    const i = new Image();
    i.src = src;
    img = i;
  });

  const show = (id: string) => {
    setCurrent(id);
    draw = style().make();
    store.set("viz-estilo-id", id);
    setChip(true);
    window.clearTimeout(chipTimer);
    chipTimer = window.setTimeout(() => setChip(false), 2200);
  };
  const next = () => {
    const list = enabled().length ? enabled() : ids;
    if (shuffle() && list.length > 1) {
      const others = list.filter((id) => id !== current());
      return show(others[Math.floor(Math.random() * others.length)]);
    }
    const i = list.indexOf(current());
    show(list[(i + 1) % list.length]);
  };
  const toggle = (id: string) => {
    const now = enabled().includes(id) ? enabled().filter((x) => x !== id) : ids.filter((x) => x === id || enabled().includes(x));
    if (!now.length) return;
    setEnabled(now);
    store.set("viz-lista", now);
  };
  const pick = (id: string) => {
    if (!enabled().includes(id)) toggle(id);
    show(id);
  };

  let since = Date.now();
  createEffect(on(() => current(), () => (since = Date.now())));
  createEffect(on(() => media.title, (t, before) => auto() === -1 && before !== undefined && t !== before && next()));
  const autoTimer = window.setInterval(() => {
    if (auto() > 0 && !menu() && Date.now() - since >= auto() * 1000) next();
  }, 1000);

  const ask = () =>
    void cmd<{ erro?: string }>("visualizador")
      .then((r) => setErro(r?.erro ?? ""))
      .catch(() => undefined);

  onMount(() => {
    ask();
    const keep = window.setInterval(ask, 3000);
    const off = onViz((v) => {
      target = v.b;
      wave = v.w ?? [];
      last = performance.now();
    });
    let frame = 0;
    let prev = performance.now();
    const tick = (now: number) => {
      frame = requestAnimationFrame(tick);
      const dt = Math.min(100, now - prev);
      prev = now;
      const w = canvas.clientWidth;
      const h = canvas.clientHeight;
      if (!w || !h) return;
      const dpr = window.devicePixelRatio || 1;
      if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
        canvas.width = Math.round(w * dpr);
        canvas.height = Math.round(h * dpr);
      }
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, w, h);
      const stale = now - last > 400;
      const n = target.length || 28;
      for (let i = 0; i < n; i++) {
        const want = stale ? 0 : (target[i] ?? 0);
        const cur = shown[i] ?? 0;
        shown[i] = want > cur ? cur + (want - cur) * 0.6 : cur + (want - cur) * 0.12;
        peaks[i] = Math.max(shown[i], (peaks[i] ?? 0) - 0.008);
      }
      shown.length = peaks.length = n;
      const bass = shown.slice(0, 5).reduce((a, v) => a + v, 0) / 5;
      const energy = shown.reduce((a, v) => a + v, 0) / n;
      avgBass = avgBass * 0.96 + bass * 0.04;
      const beat = bass > avgBass * 1.18 && bass > 0.35 && now - lastBeat > 220;
      if (beat) lastBeat = now;
      const { hue, sat } = hueOf(artColor());
      draw(ctx, { w, h, bands: shown, peaks, wave: stale ? [] : wave, bass, energy, beat, dt, hue, sat, img });
    };
    frame = requestAnimationFrame(tick);
    onCleanup(() => {
      cancelAnimationFrame(frame);
      window.clearInterval(keep);
      window.clearInterval(autoTimer);
      window.clearTimeout(chipTimer);
      off();
    });
  });

  const position = () => (enabled().indexOf(current()) >= 0 ? `${enabled().indexOf(current()) + 1}/${enabled().length}` : "fora da lista");

  return (
    <div class="viz" onClick={() => !menu() && next()}>
      <canvas ref={canvas} />
      <button class="round ghost small viz-menu-btn" onClick={(e) => (e.stopPropagation(), setMenu(true))} aria-label="Escolher estilos">
        <SlidersHorizontal size={18} />
      </button>
      <div class="viz-chip" classList={{ on: chip() && !menu() }}>
        <b>{style().nome}</b>
        <span>{position()} · toque para trocar</span>
      </div>
      <Show when={erro()}>
        <small class="viz-err dim">Não consegui ouvir o som do PC: {erro()}</small>
      </Show>
      <Show when={menu()}>
        <div class="viz-sheet" onClick={(e) => e.stopPropagation()}>
          <div class="viz-sheet-head">
            <b>Estilos</b>
            <span class="dim">toque para ver · ✓ entra na troca</span>
            <button class="round ghost small" onClick={() => setMenu(false)} aria-label="Fechar">
              <X size={18} />
            </button>
          </div>
          <div class="viz-grid">
            <For each={STYLES}>
              {(x) => (
                <div class="viz-opt" classList={{ cur: x.id === current(), off: !enabled().includes(x.id) }} onClick={() => pick(x.id)}>
                  <span>{x.nome}</span>
                  <button class="viz-check" classList={{ on: enabled().includes(x.id) }} onClick={(e) => (e.stopPropagation(), toggle(x.id))} aria-label={`Incluir ${x.nome}`}>
                    <Show when={enabled().includes(x.id)}>
                      <Check size={13} />
                    </Show>
                  </button>
                </div>
              )}
            </For>
          </div>
          <div class="viz-row">
            <span>Trocar sozinho</span>
            <div class="seg">
              <For each={AUTO}>
                {(a) => (
                  <button classList={{ on: auto() === a.v }} onClick={() => (setAuto(a.v), store.set("viz-auto", a.v), (since = Date.now()))}>
                    {a.nome}
                  </button>
                )}
              </For>
            </div>
          </div>
          <div class="viz-row">
            <span>Ordem</span>
            <div class="seg">
              <button classList={{ on: !shuffle() }} onClick={() => (setShuffle(false), store.set("viz-aleatorio", false))}>
                Na sequência
              </button>
              <button classList={{ on: shuffle() }} onClick={() => (setShuffle(true), store.set("viz-aleatorio", true))}>
                Aleatória
              </button>
            </div>
            <button class="btn ghost small-btn" onClick={() => (setEnabled(ids), store.set("viz-lista", ids))}>
              Marcar todos
            </button>
          </div>
        </div>
      </Show>
    </div>
  );
}

type Row = { nome: string; volume: number; mudo: boolean; nivel: number };

function Mixer(): JSX.Element {
  const [rows, setRows] = createSignal<Row[]>([]);
  const [erro, setErro] = createSignal("");
  let busy = false;
  const load = () => {
    if (busy) return;
    void cmd<Row[]>("mixer")
      .then((r) => {
        setRows(r ?? []);
        setErro("");
      })
      .catch((e) => setErro(e instanceof Error ? e.message : String(e)));
  };
  const set = (nome: string, args: { volume?: number; mudo?: boolean }) => {
    setRows((l) => l.map((r) => (r.nome === nome ? { ...r, ...args } : r)));
    busy = true;
    void cmd<Row[]>("mixer_set", { nome, ...args })
      .then((r) => r && setRows(r))
      .catch(feedback)
      .finally(() => (busy = false));
  };
  const master = () => sys()?.volume;
  const setMaster = (args: { nivel?: number; mudo?: boolean }) => void cmd("volume", args).catch(feedback);

  onMount(() => {
    load();
    const t = window.setInterval(load, 700);
    onCleanup(() => window.clearInterval(t));
  });

  return (
    <div class="mixer">
      <Show when={master()}>
        {(m) => (
          <div class="mix-row main">
            <button class="mix-mute" classList={{ off: m().mudo }} onClick={() => setMaster({ mudo: !m().mudo })} aria-label="Mudo">
              <Show when={!m().mudo} fallback={<VolumeX size={18} />}>
                <Volume2 size={18} />
              </Show>
            </button>
            <b>PC</b>
            <div class="mix-bar" onClick={(ev) => setMaster({ nivel: along(ev) })}>
              <i style={{ width: `${m().nivel}%` }} />
            </div>
            <span class="mono dim">{Math.round(m().nivel)}</span>
          </div>
        )}
      </Show>
      <For each={rows()} fallback={<div class="side-empty dim">{erro() || "Nenhum programa com som agora"}</div>}>
        {(r) => (
          <div class="mix-row" classList={{ muted: r.mudo }}>
            <button class="mix-mute" classList={{ off: r.mudo }} onClick={() => set(r.nome, { mudo: !r.mudo })} aria-label={`Mudo ${r.nome}`}>
              <Show when={!r.mudo} fallback={<VolumeX size={18} />}>
                <Volume2 size={18} />
              </Show>
            </button>
            <b>{r.nome}</b>
            <div class="mix-bar" onClick={(ev) => set(r.nome, { volume: along(ev) })}>
              <i style={{ width: `${r.volume}%` }} />
              <em style={{ width: `${r.mudo ? 0 : (r.nivel * r.volume) / 100}%` }} />
            </div>
            <span class="mono dim">{r.volume}</span>
          </div>
        )}
      </For>
    </div>
  );
}

export function Musica(): JSX.Element {
  const [view, setView] = createSignal<View>(saved());
  const go = (step: number) => {
    const v = VIEWS[(VIEWS.indexOf(view()) + step + VIEWS.length) % VIEWS.length];
    setView(v);
    try {
      localStorage.setItem("musica-vista", v);
    } catch {
      /* ignore */
    }
  };

  const seek = (ev: MouseEvent) => {
    const bar = ev.currentTarget as HTMLElement;
    const r = bar.getBoundingClientRect();
    const ms = Math.round(((ev.clientX - r.left) / r.width) * media.durationMs);
    setMedia({ positionMs: ms, sampledAt: Date.now() });
    void cmd("media", { action: "seek", positionMs: ms }).catch(() => undefined);
  };

  return (
    <div class="music" style={{ "--art": art() ? `url(${art()})` : "none" }}>
      <div class="music-bg" />
      <Show
        when={media.active}
        fallback={
          <div class="empty-music">
            <Music2 size={42} />
            <b>Nada tocando no PC</b>
            <span class="dim">Dê play no Spotify ou no navegador</span>
          </div>
        }
      >
        <div class="player">
          <div class="art" style={{ "background-image": art() ? `url(${art()})` : undefined }}>
            <Show when={!art()}>
              <Music2 size={48} />
            </Show>
          </div>
          <div class="meta">
            <b class="title">{media.title}</b>
            <span class="dim">{media.artist}</span>
          </div>
          <div class="progress" onClick={seek}>
            <i style={{ width: `${media.durationMs ? (position() / media.durationMs) * 100 : 0}%` }} />
          </div>
          <div class="times mono dim">
            <span>{mmss(position())}</span>
            <span>{mmss(media.durationMs)}</span>
          </div>
          <div class="controls">
            <button class="round ghost" onClick={() => control("prev")} aria-label="Anterior">
              <SkipBack size={22} />
            </button>
            <button class="round big" onClick={() => control("toggle")} aria-label="Tocar ou pausar">
              <Show when={media.playing} fallback={<Play size={28} />}>
                <Pause size={28} />
              </Show>
            </button>
            <button class="round ghost" onClick={() => control("next")} aria-label="Próxima">
              <SkipForward size={22} />
            </button>
          </div>
        </div>
      </Show>
      <div class="music-side">
        <div class="side-head">
          <button class="round ghost small" onClick={() => go(-1)} aria-label="Anterior">
            <ChevronLeft size={20} />
          </button>
          <b>{NAMES[view()]}</b>
          <div class="side-dots">
            <For each={VIEWS}>{(v) => <i classList={{ on: v === view() }} />}</For>
          </div>
          <button class="round ghost small" onClick={() => go(1)} aria-label="Próximo">
            <ChevronRight size={20} />
          </button>
        </div>
        <div class="side-body">
          <Show when={view() === "letra"}>
            <Letra />
          </Show>
          <Show when={view() === "visual"}>
            <Visualizador />
          </Show>
          <Show when={view() === "mixer"}>
            <Mixer />
          </Show>
        </div>
      </div>
    </div>
  );
}
