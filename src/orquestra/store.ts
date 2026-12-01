import { createStore, produce } from "solid-js/store";
import { isTauri, quiet } from "../lib/ipc";

export type CardKind = "claude" | "codex" | "cmd" | "powershell" | "externo" | "nota" | "portal";
/** "testador": created by a worker, answers only to it, works only on tests. */
export type Role = "maestro" | "trabalhador" | "testador";
export type Card = {
  id: string; name: string; kind: CardKind; cwd: string; session?: string; role: Role; text?: string;
  /** The process was running the last time we knew (it comes back by itself when the canvas opens). */
  running?: boolean;
  /** Portal cards: last address and device. */
  url?: string;
  device?: "desktop" | "iphone" | "galaxy" | "android";
  /** Claude model/effort (`--model`, `--effort`); empty = Claude Code default. */
  model?: string;
  effort?: string;
  /** Card id of who created this agent (maestro → worker, worker → tester); it may remove it. */
  owner?: string;
  /** MCP servers it may use without asking each time (`mcp__name`), given by who created it. */
  allow?: string[];
  /** Claude permission mode: normal (edits alone, asks before commands), auto (Claude approves what's safe), planejar (read-only). */
  mode?: Mode;
  x: number; y: number; w: number; h: number;
};
export type Mode = "normal" | "auto" | "planejar";
export const MODES: { key: Mode; nome: string; dica: string }[] = [
  { key: "normal", nome: "Normal", dica: "Edita arquivos sozinho; comandos no terminal pedem sua aprovação." },
  { key: "auto", nome: "Auto", dica: "O próprio Claude aprova o que for seguro e quase nunca para esperando. Use em tarefa de confiança." },
  { key: "planejar", nome: "Planejar", dica: "Só lê e planeja; não altera nada." },
];
export const asMode = (m: unknown): Mode | undefined => (m === "auto" || m === "planejar" || m === "normal" ? m : undefined);
export type Link = { a: string; b: string };
export type OrqDoc = { cards: Card[]; links: Link[]; view: { x: number; y: number; z: number }; dispensados?: string[] };

export const KIND_NAME: Record<CardKind, string> = {
  claude: "Claude Code", codex: "Codex", cmd: "CMD", powershell: "PowerShell", externo: "Claude (fora do canvas)", nota: "Nota", portal: "Portal (navegador)",
};

export const [doc, setDoc] = createStore<OrqDoc>({ cards: [], links: [], view: { x: 0, y: 0, z: 1 } });

/** Cards created in this window that should start their process on mount. */
export const autostart = new Set<string>();

let saveT = 0;
/** Debounced save of the layout to orquestra.json (Rust). */
export function saveSoon(): void {
  if (!isTauri) return;
  clearTimeout(saveT);
  saveT = window.setTimeout(() => {
    // external (view-only) cards are rebuilt from live hook events, never persisted
    const plain = JSON.parse(JSON.stringify(doc)) as OrqDoc;
    plain.cards = plain.cards.filter((c) => c.kind !== "externo");
    plain.links = plain.links.filter((l) => plain.cards.some((c) => c.id === l.a) && plain.cards.some((c) => c.id === l.b));
    void quiet("orq_save", { doc: plain });
  }, 600);
}

export async function loadDoc(): Promise<void> {
  const d = await quiet<OrqDoc>("orq_load");
  if (d && Array.isArray(d.cards)) setDoc({ cards: d.cards, links: d.links ?? [], view: d.view ?? { x: 0, y: 0, z: 1 } });
}

export function updateCard(id: string, patch: Partial<Card>): void {
  setDoc("cards", (c) => c.id === id, patch);
  saveSoon();
}

export function addCard(c: Card): void {
  setDoc("cards", (l) => [...l, c]);
  saveSoon();
}

export function removeCard(id: string): void {
  setDoc(produce((d) => {
    d.cards = d.cards.filter((c) => c.id !== id);
    d.links = d.links.filter((l) => l.a !== id && l.b !== id);
  }));
  saveSoon();
}

export function addLink(a: string, b: string): void {
  if (a === b || doc.links.some((l) => (l.a === a && l.b === b) || (l.a === b && l.b === a))) return;
  setDoc("links", (l) => [...l, { a, b }]);
  saveSoon();
}

export function removeLink(a: string, b: string): void {
  setDoc("links", (l) => l.filter((x) => !(x.a === a && x.b === b)));
  saveSoon();
}

export function setView(v: Partial<OrqDoc["view"]>): void {
  setDoc("view", v);
  saveSoon();
}

/** A Claude seen running outside the canvas becomes a real card that resumes the same conversation. */
export function adoptExternal(c: Card, newId: string): Card | null {
  if (c.kind !== "externo" || !c.session) return null;
  return { ...c, id: newId, kind: "claude", w: 660, h: 400 };
}

/** Cards that should `--resume` their session as soon as they mount. */
export const autoresume = new Set<string>();

/** What to do with a card when the canvas opens and its process is not alive. */
export function restoreAction(c: Card): "start" | "resume" | null {
  if (!c.running || c.kind === "nota" || c.kind === "externo") return null;
  return c.kind === "claude" && c.session ? "resume" : "start";
}

export const MODELS = ["", "opus", "sonnet", "haiku", "fable"];
export const EFFORTS = ["", "low", "medium", "high", "xhigh", "max"];

export type CreateEv = { id: string; name: string; cwd: string; model: string; effort: string; owner: string; role?: Role; allow?: string[]; mode?: string };

/** Agents created by `id` (a worker's tester): they go away together with it. */
export function createdBy(cards: Card[], id: string): string[] {
  return cards.filter((c) => c.owner === id).map((c) => c.id);
}

/** Card for an agent the maestro created: a column to the right of the maestro, never on top of a sibling. */
export function cardFromCreate(cards: Card[], ev: CreateEv): Card | null {
  const m = cards.find((c) => c.id === ev.owner);
  if (!m) return null;
  const W = 560, H = 360, x = m.x + m.w + 90;
  let y = m.y;
  for (const c of cards) if (c.owner === ev.owner && c.x === x) y = Math.max(y, c.y + c.h + 30);
  return {
    id: ev.id, name: ev.name, kind: "claude", cwd: ev.cwd || m.cwd, role: ev.role === "testador" ? "testador" : "trabalhador",
    model: ev.model, effort: ev.effort, owner: ev.owner, ...(ev.allow?.length ? { allow: ev.allow } : {}),
    ...(asMode(ev.mode) && ev.mode !== "normal" ? { mode: asMode(ev.mode) } : {}),
    session: crypto.randomUUID(), x, y, w: W, h: H,
  };
}

/** The user closed an "externo" card: remember its session so the next hook doesn't bring it back. */
export function dismissExternal(c: Card): void {
  if (c.kind !== "externo" || !c.session) return;
  const d = new Set(doc.dispensados ?? []);
  d.add(c.session);
  setDoc("dispensados", [...d].slice(-200));
  saveSoon();
}
