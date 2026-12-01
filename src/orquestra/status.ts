// Per-session Claude Code status, built from the hook events (pure, testable).

export type SPhase = "idle" | "thinking" | "read" | "edit" | "test" | "waiting" | "done";
export type Session = { id: string; phase: SPhase; title: string; detail: string; cwd: string; last: number };
export type Sessions = Record<string, Session>;

export const SPHASE_LABEL: Record<SPhase, string> = {
  idle: "Parado", thinking: "Pensando", read: "Lendo", edit: "Editando", test: "Testando", waiting: "Esperando você", done: "Pronto",
};

const READ = /^(Read|Grep|Glob|LS|WebFetch|WebSearch|NotebookRead|TodoRead)$/;
const EDIT = /^(Edit|MultiEdit|Write|NotebookEdit)$/;
const TEST = /\b(test|tests|jest|vitest|pytest|cargo (test|check|clippy)|go test|npm (run )?(test|lint|build|check)|tsc|eslint)\b/i;

const base = (file: unknown): string => String(file ?? "").split(/[\\/]/).pop() ?? "";

export function applyHook(s: Sessions, e: Record<string, unknown>, now: number): Sessions {
  const id = String(e.session_id ?? "");
  if (!id) return s;
  const ev = String(e.hook_event_name ?? "");
  const prev: Session = s[id] ?? { id, phase: "idle", title: "", detail: "", cwd: String(e.cwd ?? ""), last: now };
  const next: Session = { ...prev, cwd: String(e.cwd ?? prev.cwd), last: now };
  const tool = String(e.tool_name ?? "");
  const input = (e.tool_input ?? {}) as Record<string, unknown>;
  switch (ev) {
    case "UserPromptSubmit": {
      const p = String(e.prompt ?? "").split("\n")[0].trim();
      next.phase = "thinking";
      next.title = p.length > 80 ? `${p.slice(0, 78)}…` : p;
      next.detail = "";
      break;
    }
    case "PreToolUse":
      if (READ.test(tool)) {
        next.phase = "read";
        next.detail = base(input.file_path ?? input.path ?? input.pattern ?? input.url);
      } else if (EDIT.test(tool)) {
        next.phase = "edit";
        next.detail = base(input.file_path ?? input.notebook_path);
      } else if (tool === "Bash" && TEST.test(String(input.command ?? ""))) {
        next.phase = "test";
        next.detail = String(input.command ?? "").slice(0, 60);
      } else {
        next.phase = "thinking";
        next.detail = tool === "Bash" ? String(input.command ?? "").slice(0, 60) : tool;
      }
      break;
    case "PostToolUse":
      if (prev.phase === "waiting") next.phase = "thinking";
      break;
    case "Notification":
      next.phase = "waiting";
      next.detail = String(e.message ?? "");
      break;
    case "Stop":
      next.phase = "done";
      next.detail = "";
      break;
    case "SubagentStop":
      break;
    case "SessionEnd": {
      const rest = { ...s };
      delete rest[id];
      return rest;
    }
    default:
      return s;
  }
  return { ...s, [id]: next };
}

/** A session with no hook event for this long is considered gone (killed terminal, crash). */
export const STALE_MS = 15 * 60_000;

export function summary(s: Sessions, now = Date.now()): { working: number; waiting: number; total: number } {
  const all = Object.values(s).filter((x) => now - x.last < STALE_MS);
  return {
    working: all.filter((x) => x.phase !== "waiting" && x.phase !== "done" && x.phase !== "idle").length,
    waiting: all.filter((x) => x.phase === "waiting").length,
    total: all.length,
  };
}

/**
 * What to do with the "externo" card of a session (a Claude opened outside the canvas) on a hook event.
 * `hasCard`: some card already shows this session. `dismissed`: the user closed its card (don't bring it back).
 */
export function externalAction(event: string, hasCard: boolean, dismissed: boolean): "criar" | "remover" | "nada" {
  if (event === "SessionEnd") return hasCard ? "remover" : "nada";
  return hasCard || dismissed ? "nada" : "criar";
}
