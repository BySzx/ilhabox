// @vitest-environment node
import { describe, expect, it } from "vitest";
import { noteFromEvent } from "./notes";

const card = (id: string, x: number, y: number) => ({ id, name: id, kind: "claude" as const, cwd: "", role: "trabalhador" as const, x, y, w: 600, h: 400 });

describe("noteFromEvent", () => {
  it("cola a nota abaixo do remetente e liga os dois", () => {
    const r = noteFromEvent([card("a", 100, 50)], "a", "achei 2 bugs", "n1");
    expect(r).not.toBeNull();
    expect(r!.card).toMatchObject({ id: "n1", kind: "nota", text: "achei 2 bugs", x: 100, y: 50 + 400 + 30 });
    expect(r!.link).toEqual({ a: "a", b: "n1" });
  });

  it("empilha notas do mesmo remetente sem sobrepor", () => {
    const n1 = { ...noteFromEvent([card("a", 100, 50)], "a", "um", "n1")!.card };
    const r = noteFromEvent([card("a", 100, 50), n1], "a", "dois", "n2")!;
    expect(r.card.y).toBeGreaterThanOrEqual(n1.y + n1.h + 10);
  });

  it("remetente desconhecido → null", () => {
    expect(noteFromEvent([card("a", 0, 0)], "x", "oi", "n1")).toBeNull();
  });
});
