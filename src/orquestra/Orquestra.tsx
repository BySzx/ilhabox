import { createMemo, createSignal, For, onMount, Show, type JSX } from "solid-js";
import { Clawd } from "./Clawd";
import { isTauri, on, quiet } from "../lib/ipc";
import { CardView } from "./CardView";
import { setFila } from "./fila";
import { NewCard } from "./NewCard";
import { NOTE_H, NOTE_W, noteFromEvent } from "./notes";
import { applyHook, externalAction, SPHASE_LABEL, summary, type Sessions } from "./status";
import { addCard, addLink, autostart, cardFromCreate, doc, loadDoc, removeCard, removeLink, setDoc, setView, type Card, type CreateEv } from "./store";
import "./orquestra.css";

type Pt = { x: number; y: number };

/** Point on the border of card c facing point t (for rigid links between edges). */
function edgePoint(c: Card, t: Pt): Pt {
  const cx = c.x + c.w / 2, cy = c.y + c.h / 2;
  const dx = t.x - cx, dy = t.y - cy;
  if (!dx && !dy) return { x: cx, y: cy };
  const s = Math.min(Math.abs(c.w / 2 / (dx || 1e-9)), Math.abs(c.h / 2 / (dy || 1e-9)));
  return { x: cx + dx * s, y: cy + dy * s };
}

function linkPath(a: Card, b: Card): string {
  const ca = { x: a.x + a.w / 2, y: a.y + a.h / 2 }, cb = { x: b.x + b.w / 2, y: b.y + b.h / 2 };
  const p = edgePoint(a, cb), q = edgePoint(b, ca);
  const mx = (p.x + q.x) / 2;
  // fixed S-curve: same shape every time, no rope physics
  return Math.abs(q.x - p.x) > Math.abs(q.y - p.y)
    ? `M${p.x},${p.y} C${mx},${p.y} ${mx},${q.y} ${q.x},${q.y}`
    : `M${p.x},${p.y} C${p.x},${(p.y + q.y) / 2} ${q.x},${(p.y + q.y) / 2} ${q.x},${q.y}`;
}

export function Orquestra(): JSX.Element {
  let stage!: HTMLDivElement;
  const [sessions, setSessions] = createSignal<Sessions>({});
  const [focus, setFocus] = createSignal<string | null>(null);
  const [linking, setLinking] = createSignal<{ from: string; to: Pt } | null>(null);
  const [selLink, setSelLink] = createSignal<string | null>(null);
  const [adding, setAdding] = createSignal(false);
  const [kinds, setKinds] = createSignal<string[]>(["cmd", "powershell"]);
  type Msg = { from: string; to: string; texto: string; status: "fila" | "entregue" | "perdida" | "cancelada"; at: number };
  const [convo, setConvo] = createSignal<Msg[]>([]);
  const [pulse, setPulse] = createSignal<Set<string>>(new Set());
  const nameOf = (id: string) => doc.cards.find((c) => c.id === id)?.name ?? "?";
  const flashLink = (a: string, b: string) => {
    const k = [a, b].sort().join("|");
    setPulse((s) => new Set(s).add(k));
    setTimeout(() => setPulse((s) => { const n = new Set(s); n.delete(k); return n; }), 1600);
  };

  const sessionOf = (c: Card) => (c.session ? sessions()[c.session] : undefined);

  /** Hook events → per-session status; unknown sessions become view-only cards. */
  const onHook = (e: Record<string, unknown>) => {
    const next = applyHook(sessions(), e, Date.now());
    setSessions(next);
    const sid = String(e.session_id ?? "");
    if (!sid) return;
    const ext = doc.cards.find((c) => c.kind === "externo" && c.session === sid);
    const act = externalAction(String(e.hook_event_name ?? ""), doc.cards.some((c) => c.session === sid), (doc.dispensados ?? []).includes(sid));
    if (act === "remover" && ext) {
      removeCard(ext.id); // the session ended: its view-only card goes away by itself
      return;
    }
    if (act !== "criar") return;
    const s = next[sid];
    if (!s) return;
    // unknown sessions are never attached to a canvas card by guessing (it could be your own Claude in the same folder)
    const last = doc.cards.reduce((m, c) => Math.max(m, c.y + c.h), 0);
    setDoc("cards", (l) => [
      ...l,
      { id: `ext-${sid}`, name: s.cwd.split(/[\\/]/).pop() || "Claude", kind: "externo", cwd: s.cwd, session: sid, role: "trabalhador", x: 40, y: last + 40, w: 420, h: 190 },
    ]);
  };

  onMount(async () => {
    document.title = "IlhaBox · Orquestra";
    // F11 from anywhere in the window (also while a terminal has focus)
    window.addEventListener("keydown", (e) => {
      if (e.key !== "F11") return;
      e.preventDefault();
      void quiet("win_fullscreen");
    });
    await loadDoc();
    on<Record<string, unknown>>("claude", onHook);
    on<{ from: string; to: string; texto: string; fila: boolean }>("orq-msg", (m) => {
      const st: Msg["status"] = m.fila ? "fila" : "entregue";
      setConvo((l) => [{ from: m.from, to: m.to, texto: m.texto, status: st, at: Date.now() }, ...l].slice(0, 40));
      flashLink(m.from, m.to);
    });
    on<{ to: string; status: "entregue" | "perdida" | "cancelada" }>("orq-msg-status", (s) => {
      setConvo((l) => {
        // the outbox delivers the oldest queued message first (list is newest-first)
        let i = -1;
        l.forEach((m, j) => { if (m.to === s.to && m.status === "fila") i = j; });
        if (i < 0) return l;
        const n = [...l];
        n[i] = { ...n[i], status: s.status };
        return n;
      });
    });
    on<CreateEv>("orq-create", (ev) => {
      const c = cardFromCreate(doc.cards, ev);
      if (!c) return;
      autostart.add(c.id);
      addCard(c);
      addLink(ev.owner, c.id);
    });
    on<{ id: string }>("orq-remove", (ev) => removeCard(ev.id));
    on<{ card: string; n: number }>("orq-fila", (ev) => setFila(ev.card, ev.n));
    on<{ from: string; texto: string }>("orq-note", (n) => {
      const r = noteFromEvent(doc.cards, n.from, n.texto, crypto.randomUUID());
      if (!r) return;
      addCard(r.card);
      addLink(r.link.a, r.link.b);
    });
    if (isTauri) {
      setKinds((await quiet<string[]>("pty_which")) ?? kinds());
      setHooksOk((await quiet<{ hooks: boolean }>("orq_hooks", { install: false }))?.hooks ?? true);
    }
    if (!doc.cards.length) setAdding(true);
  });

  // ---------------------------------------------------------------- pan / zoom
  const toWorld = (cx: number, cy: number): Pt => {
    const r = stage.getBoundingClientRect();
    return { x: (cx - r.left - doc.view.x) / doc.view.z, y: (cy - r.top - doc.view.y) / doc.view.z };
  };

  const onBgDown = (e: PointerEvent) => {
    if (e.button !== 0 && e.button !== 1) return;
    setFocus(null);
    setSelLink(null);
    (document.activeElement as HTMLElement | null)?.blur();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const sx = e.clientX, sy = e.clientY, ox = doc.view.x, oy = doc.view.y;
    el.classList.add("panning");
    const move = (m: PointerEvent) => setDoc("view", { x: ox + m.clientX - sx, y: oy + m.clientY - sy });
    const up = () => {
      el.classList.remove("panning");
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      setView({});
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };

  const onWheel = (e: WheelEvent) => {
    // inside a terminal the wheel scrolls the terminal, unless Ctrl is held
    if ((e.target as HTMLElement).closest(".card-body") && !e.ctrlKey) return;
    e.preventDefault();
    const r = stage.getBoundingClientRect();
    const mx = e.clientX - r.left, my = e.clientY - r.top;
    const z0 = doc.view.z;
    const z = Math.min(2, Math.max(0.3, z0 * Math.exp(-e.deltaY * 0.0015)));
    setView({ z, x: mx - ((mx - doc.view.x) * z) / z0, y: my - ((my - doc.view.y) * z) / z0 });
  };

  const fitAll = () => {
    if (!doc.cards.length) return setView({ x: 0, y: 0, z: 1 });
    const minX = Math.min(...doc.cards.map((c) => c.x)), minY = Math.min(...doc.cards.map((c) => c.y));
    const maxX = Math.max(...doc.cards.map((c) => c.x + c.w)), maxY = Math.max(...doc.cards.map((c) => c.y + c.h));
    const r = stage.getBoundingClientRect();
    const z = Math.min(1.2, Math.max(0.3, Math.min((r.width - 80) / (maxX - minX), (r.height - 80) / (maxY - minY))));
    setView({ z, x: (r.width - (maxX - minX) * z) / 2 - minX * z, y: (r.height - (maxY - minY) * z) / 2 - minY * z });
  };

  const centerOn = (c: Card) => {
    const r = stage.getBoundingClientRect();
    const z = Math.max(doc.view.z, 0.8);
    setView({ z, x: r.width / 2 - (c.x + c.w / 2) * z, y: r.height / 2 - (c.y + c.h / 2) * z });
    setFocus(c.id);
  };

  // ---------------------------------------------------------------- links
  const startLink = (from: string, e: PointerEvent) => {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    setLinking({ from, to: toWorld(e.clientX, e.clientY) });
    const move = (m: PointerEvent) => setLinking({ from, to: toWorld(m.clientX, m.clientY) });
    const up = (u: PointerEvent) => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      const w = toWorld(u.clientX, u.clientY);
      const target = doc.cards.find((c) => c.id !== from && w.x >= c.x && w.x <= c.x + c.w && w.y >= c.y && w.y <= c.y + c.h);
      if (target) addLink(from, target.id);
      setLinking(null);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
  };

  const onKey = (e: KeyboardEvent) => {
    const tag = (e.target as HTMLElement).tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    if ((e.key === "Delete" || e.key === "Backspace") && selLink()) {
      const [a, b] = selLink()!.split("|");
      removeLink(a, b);
      setSelLink(null);
    }
  };

  const byId = createMemo(() => new Map(doc.cards.map((c) => [c.id, c])));
  const sum = createMemo(() => summary(sessions()));
  const [hooksOk, setHooksOk] = createSignal(true);
  const banda = createMemo(() =>
    doc.cards.filter((c) => c.kind !== "nota").sort((a, b) => {
      const w = (c: Card) => (sessionOf(c)?.phase === "waiting" ? 0 : c.role === "maestro" ? 1 : 2);
      return w(a) - w(b);
    }),
  );

  const create = (c: Omit<Card, "x" | "y" | "w" | "h">) => {
    const r = stage.getBoundingClientRect();
    const center = toWorld(r.left + r.width / 2, r.top + r.height / 2);
    const own = doc.cards.filter((x) => x.kind !== "externo" && x.kind !== "nota");
    // first card in the middle of the view; next ones to the right of the rightmost card (never on top of another)
    const right = own.reduce<Card | null>((m, x) => (!m || x.x + x.w > m.x + m.w ? x : m), null);
    const card: Card = right
      ? { ...c, x: right.x + right.w + 80, y: right.y, w: 660, h: 400 }
      : { ...c, x: center.x - 330, y: center.y - 200, w: 660, h: 400 };
    addCard(card);
    setFocus(card.id);
    setAdding(false);
    queueMicrotask(() => centerOn(card));
  };

  return (
    <div class="orq" tabIndex={-1} onKeyDown={onKey}>
      <aside class="banda">
        <div class="banda-head">
          <Clawd size={20} mood={sum().working ? "busy" : "look"} />
          <div>
            <div class="banda-title">Orquestra</div>
            <div class="dim mono banda-sum">
              {sum().working} TRABALHANDO · {sum().waiting} ESPERANDO VOCÊ
            </div>
          </div>
        </div>
        <div class="banda-btns">
          <button class="btn primary banda-add" onClick={() => setAdding(true)}>+ Novo agente</button>
          <button
            class="btn"
            onClick={() => {
              const r = stage.getBoundingClientRect();
              const c = toWorld(r.left + r.width / 2, r.top + r.height / 2);
              const id = crypto.randomUUID();
              addCard({ id, name: "Nota", kind: "nota", cwd: "", role: "trabalhador", text: "", x: c.x - NOTE_W / 2, y: c.y - NOTE_H / 2, w: NOTE_W, h: NOTE_H });
              setFocus(id);
            }}
          >
            + Nota
          </button>
          <button
            class="btn"
            title="Navegador dentro do canvas (também em modo celular). Ligue a um agente para ele usar."
            onClick={() => {
              const r = stage.getBoundingClientRect();
              const c = toWorld(r.left + r.width / 2, r.top + r.height / 2);
              const id = crypto.randomUUID();
              const n = doc.cards.filter((x) => x.kind === "portal").length + 1;
              addCard({ id, name: n === 1 ? "Portal" : `Portal ${n}`, kind: "portal", cwd: "", role: "trabalhador", device: "desktop", url: "", x: c.x - 360, y: c.y - 260, w: 720, h: 520 });
              setFocus(id);
            }}
          >
            + Portal
          </button>
        </div>
        <div class="banda-list">
          <For each={banda()}>
            {(c) => {
              const s = () => sessionOf(c);
              return (
                <button class="banda-item" classList={{ active: focus() === c.id, waiting: s()?.phase === "waiting" }} onClick={() => centerOn(c)}>
                  <span class={`card-dot s-${s()?.phase ?? "parado"}`} />
                  <span class="banda-name">
                    {c.role === "maestro" ? "♛ " : ""}
                    {c.name}
                  </span>
                  <span class="banda-st mono">{s() ? SPHASE_LABEL[s()!.phase] : c.kind === "externo" ? "" : "terminal"}</span>
                </button>
              );
            }}
          </For>
        </div>
        <Show when={convo().length}>
          <div class="convo">
            <div class="convo-title mono">CONVERSA</div>
            <For each={convo().slice(0, 8)}>
              {(m) => (
                <div class="convo-item" title={m.texto}>
                  <span class="convo-who">{nameOf(m.from)} → {nameOf(m.to)}</span>
                  <span class={`convo-st mono st-${m.status}`}>{m.status === "fila" ? "na fila" : m.status}</span>
                  <span class="convo-txt">{m.texto}</span>
                </div>
              )}
            </For>
          </div>
        </Show>
        <div class="banda-foot dim">
          Arraste o fundo para mover · Roda para zoom (Ctrl+roda sobre um terminal) · Arraste o ● de um cartão até outro para ligar · Clique numa ligação e aperte Delete para apagar
        </div>
        <div class="banda-btns">
          <button class="btn banda-fit" onClick={fitAll}>Ver todos</button>
        </div>
      </aside>

      <Show when={!hooksOk()}>
        <div class="hooks-banner">
          <span>Para ver o status dos agentes e eles conversarem, a IlhaBox precisa receber os avisos do Claude Code (hooks).</span>
          <button
            class="btn primary"
            onClick={async () => {
              await quiet("orq_hooks", { install: true });
              setHooksOk((await quiet<{ hooks: boolean }>("orq_hooks", { install: false }))?.hooks ?? false);
            }}
          >
            Instalar hooks
          </button>
          <span class="dim">Vale para Claudes abertos depois disso.</span>
        </div>
      </Show>
      <div class="orq-stage" ref={stage} onPointerDown={onBgDown} onWheel={onWheel}>
        <div class="grid" style={{ "background-size": `${24 * doc.view.z}px ${24 * doc.view.z}px`, "background-position": `${doc.view.x}px ${doc.view.y}px` }} />
        <div class="world" style={{ transform: `translate(${doc.view.x}px, ${doc.view.y}px) scale(${doc.view.z})` }}>
          <svg class="links" width="1" height="1">
            <For each={doc.links}>
              {(l) => {
                const a = () => byId().get(l.a), b = () => byId().get(l.b);
                const key = `${l.a}|${l.b}`;
                return (
                  <Show when={a() && b()}>
                    <g class="link" classList={{ sel: selLink() === key, pulse: pulse().has([l.a, l.b].sort().join("|")) }} onPointerDown={(e) => { e.stopPropagation(); setSelLink(key); }}>
                      <path class="link-hit" d={linkPath(a()!, b()!)} />
                      <path class="link-line" d={linkPath(a()!, b()!)} />
                    </g>
                  </Show>
                );
              }}
            </For>
            <Show when={linking()}>
              {(lk) => {
                const from = () => byId().get(lk().from);
                return (
                  <Show when={from()}>
                    <line class="link-draft" x1={from()!.x + from()!.w} y1={from()!.y + from()!.h / 2} x2={lk().to.x} y2={lk().to.y} />
                  </Show>
                );
              }}
            </Show>
          </svg>
          <For each={doc.cards}>
            {(c) => (
              <CardView card={c} session={sessionOf(c)} focused={focus() === c.id} onFocus={() => setFocus(c.id)} onLinkStart={(e) => startLink(c.id, e)} />
            )}
          </For>
        </div>
        <Show when={!doc.cards.length && !adding()}>
          <div class="orq-empty">
            <Clawd size={64} />
            <p>Nenhum agente ainda.</p>
            <button class="btn primary" onClick={() => setAdding(true)}>+ Novo agente</button>
          </div>
        </Show>
      </div>

      <Show when={adding()}>
        <NewCard kinds={kinds()} onCancel={() => setAdding(false)} onCreate={create} />
      </Show>
    </div>
  );
}
