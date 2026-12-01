// @vitest-environment node
import { describe, expect, it } from "vitest";
import { restoreAction, type Card } from "./store";

const base: Card = { id: "a", name: "A", kind: "cmd", cwd: "C:/p", role: "trabalhador", x: 0, y: 0, w: 600, h: 400 };

describe("restoreAction (cartão que estava rodando volta sozinho)", () => {
  it("CMD/PowerShell que estava rodando → inicia de novo", () => {
    expect(restoreAction({ ...base, running: true })).toBe("start");
    expect(restoreAction({ ...base, kind: "powershell", running: true })).toBe("start");
  });
  it("Claude que estava rodando → retoma a mesma conversa", () => {
    expect(restoreAction({ ...base, kind: "claude", session: "0b5e7c1a-1111-4222-8333-944455556666", running: true })).toBe("resume");
  });
  it("Claude sem sessão → começa nova", () => {
    expect(restoreAction({ ...base, kind: "claude", running: true })).toBe("start");
  });
  it("parado, nota ou externo → nada", () => {
    expect(restoreAction(base)).toBeNull();
    expect(restoreAction({ ...base, running: false })).toBeNull();
    expect(restoreAction({ ...base, kind: "nota", running: true })).toBeNull();
    expect(restoreAction({ ...base, kind: "externo", running: true })).toBeNull();
  });
});
