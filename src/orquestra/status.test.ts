// @vitest-environment node
import { describe, expect, it } from "vitest";
import { applyHook, externalAction, summary, type Sessions } from "./status";

const ev = (session_id: string, hook_event_name: string, extra: Record<string, unknown> = {}) => ({ session_id, hook_event_name, cwd: "C:/proj", ...extra });

describe("applyHook", () => {
  it("agrupa eventos por session_id", () => {
    let s: Sessions = {};
    s = applyHook(s, ev("a", "UserPromptSubmit", { prompt: "faça X" }), 1);
    s = applyHook(s, ev("b", "PreToolUse", { tool_name: "Edit", tool_input: { file_path: "C:/p/x.ts" } }), 2);
    expect(Object.keys(s).sort()).toEqual(["a", "b"]);
    expect(s.a.phase).toBe("thinking");
    expect(s.a.title).toBe("faça X");
    expect(s.b.phase).toBe("edit");
    expect(s.b.detail).toBe("x.ts");
  });

  it("sessao_externa_unica: o mesmo session_id nunca vira duas sessões", () => {
    let s: Sessions = {};
    for (let i = 0; i < 5; i++) s = applyHook(s, ev("z", "PreToolUse", { tool_name: "Read" }), i);
    expect(Object.keys(s)).toEqual(["z"]);
  });

  it("Notification → waiting e Stop → done", () => {
    let s: Sessions = {};
    s = applyHook(s, ev("a", "UserPromptSubmit", { prompt: "x" }), 1);
    s = applyHook(s, ev("a", "Notification", { message: "Precisa de permissão" }), 2);
    expect(s.a.phase).toBe("waiting");
    expect(s.a.detail).toBe("Precisa de permissão");
    s = applyHook(s, ev("a", "Stop"), 3);
    expect(s.a.phase).toBe("done");
  });

  it("evento sem session_id é ignorado", () => {
    expect(applyHook({}, { hook_event_name: "Stop" }, 1)).toEqual({});
  });
});

describe("summary", () => {
  it("conta trabalhando e esperando você", () => {
    let s: Sessions = {};
    s = applyHook(s, ev("a", "UserPromptSubmit", { prompt: "x" }), 1);
    s = applyHook(s, ev("b", "PreToolUse", { tool_name: "Read" }), 1);
    s = applyHook(s, ev("c", "Notification", { message: "?" }), 1);
    s = applyHook(s, ev("d", "Stop"), 1);
    expect(summary(s, 2)).toEqual({ working: 2, waiting: 1, total: 4 });
  });
});

describe("sessões velhas e fim de sessão", () => {
  it("SessionEnd remove a sessão", () => {
    let s: Sessions = {};
    s = applyHook(s, ev("a", "UserPromptSubmit", { prompt: "x" }), 1);
    s = applyHook(s, ev("a", "SessionEnd"), 2);
    expect(s.a).toBeUndefined();
  });

  it("sessão trabalhando sem eventos há 15 min não conta como trabalhando", () => {
    let s: Sessions = {};
    s = applyHook(s, ev("a", "UserPromptSubmit", { prompt: "x" }), 0);
    s = applyHook(s, ev("b", "UserPromptSubmit", { prompt: "y" }), 20 * 60_000);
    expect(summary(s, 20 * 60_000 + 1000)).toEqual({ working: 1, waiting: 0, total: 1 });
  });
});

describe("cartões externos", () => {
  it("cria para sessão nova, nada se já tem cartão ou se o usuário dispensou", () => {
    expect(externalAction("UserPromptSubmit", false, false)).toBe("criar");
    expect(externalAction("UserPromptSubmit", true, false)).toBe("nada");
    expect(externalAction("PreToolUse", false, true)).toBe("nada");
  });
  it("sessão terminou: remove o cartão externo", () => {
    expect(externalAction("SessionEnd", true, false)).toBe("remover");
    expect(externalAction("SessionEnd", false, false)).toBe("nada");
  });
});
