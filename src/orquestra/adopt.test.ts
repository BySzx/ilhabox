// @vitest-environment node
import { describe, expect, it } from "vitest";
import { adoptExternal, type Card } from "./store";

const ext: Card = { id: "ext-s1", name: "meu-proj", kind: "externo", cwd: "C:/p", session: "0b5e7c1a-1111-4222-8333-944455556666", role: "trabalhador", x: 10, y: 20, w: 420, h: 190 };

describe("adoptExternal", () => {
  it("adota_externo: vira claude com id novo, mesma sessão, pasta e posição", () => {
    expect(adoptExternal(ext, "novo")).toEqual({ ...ext, id: "novo", kind: "claude", w: 660, h: 400 });
  });
  it("adota_sem_sessao", () => {
    expect(adoptExternal({ ...ext, session: undefined }, "novo")).toBeNull();
    expect(adoptExternal({ ...ext, kind: "cmd" }, "novo")).toBeNull();
  });
});
