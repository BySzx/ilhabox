// @vitest-environment node
import { describe, expect, it } from "vitest";
import { cardFromCreate, createdBy, type Card } from "./store";

const maestro: Card = { id: "m", name: "Maestro", kind: "claude", cwd: "C:/p", role: "maestro", x: 100, y: 100, w: 660, h: 400 };

describe("cardFromCreate (agente criado pelo Maestro)", () => {
  it("nasce à direita do Maestro, com modelo/esforço/dono", () => {
    const c = cardFromCreate([maestro], { id: "n1", name: "Front", cwd: "C:/p", model: "sonnet", effort: "medium", owner: "m" })!;
    expect(c).toMatchObject({ id: "n1", name: "Front", kind: "claude", role: "trabalhador", model: "sonnet", effort: "medium", owner: "m", cwd: "C:/p" });
    expect(c.x).toBeGreaterThanOrEqual(maestro.x + maestro.w + 40);
    expect(c.session).toMatch(/^[0-9a-f-]{36}$/);
  });
  it("leva as permissões dadas por quem criou (e nenhuma quando não há)", () => {
    const c = cardFromCreate([maestro], { id: "n1", name: "Tester", cwd: "", model: "sonnet", effort: "medium", owner: "m", allow: ["mcp__roblox-studio"] })!;
    expect(c.allow).toEqual(["mcp__roblox-studio"]);
    const d = cardFromCreate([maestro], { id: "n2", name: "Docs", cwd: "", model: "haiku", effort: "low", owner: "m", allow: [] })!;
    expect(d.allow).toBeUndefined();
    expect(d.mode).toBeUndefined();
    const e = cardFromCreate([maestro], { id: "n3", name: "Auto", cwd: "", model: "haiku", effort: "low", owner: "m", mode: "auto" })!;
    expect(e.mode).toBe("auto");
    const f = cardFromCreate([maestro], { id: "n4", name: "Z", cwd: "", model: "haiku", effort: "low", owner: "m", mode: "bypassPermissions" })!;
    expect(f.mode).toBeUndefined();
  });
  it("o segundo não fica em cima do primeiro", () => {
    const a = cardFromCreate([maestro], { id: "n1", name: "A", cwd: "", model: "haiku", effort: "low", owner: "m" })!;
    const b = cardFromCreate([maestro, a], { id: "n2", name: "B", cwd: "", model: "haiku", effort: "low", owner: "m" })!;
    expect(b.y).toBeGreaterThanOrEqual(a.y + a.h);
  });
  it("testador criado por um trabalhador", () => {
    const w = cardFromCreate([maestro], { id: "w1", name: "Front", cwd: "", model: "sonnet", effort: "low", owner: "m" })!;
    const t = cardFromCreate([maestro, w], { id: "t1", name: "Testa", cwd: "", model: "haiku", effort: "low", owner: "w1", role: "testador" })!;
    expect(t).toMatchObject({ role: "testador", owner: "w1", model: "haiku" });
    expect(t.x).toBeGreaterThanOrEqual(w.x + w.w + 40);
    expect(createdBy([maestro, w, t], "w1")).toEqual(["t1"]);
  });
  it("papel estranho vira trabalhador", () => {
    const c = cardFromCreate([maestro], { id: "n", name: "X", cwd: "", model: "haiku", effort: "low", owner: "m", role: "maestro" })!;
    expect(c.role).toBe("trabalhador");
  });
  it("dono desconhecido → null", () => {
    expect(cardFromCreate([maestro], { id: "n", name: "X", cwd: "", model: "haiku", effort: "low", owner: "zz" })).toBeNull();
  });
});
