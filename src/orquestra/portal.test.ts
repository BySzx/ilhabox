// @vitest-environment node
import { describe, expect, it } from "vitest";
import { contentRect } from "./portalgeom";

describe("contentRect (imagem com faixas pretas dentro do cartão)", () => {
  it("celular alto num cartão largo: faixas dos lados", () => {
    const r = contentRect(800, 600, 393, 852);
    expect(Math.round(r.h)).toBe(600);
    expect(Math.round(r.w)).toBe(277);
    expect(Math.round(r.x)).toBe(262);
    expect(r.y).toBe(0);
  });
  it("sem imagem ainda: usa o cartão todo", () => {
    expect(contentRect(800, 600, 0, 0)).toEqual({ x: 0, y: 0, w: 800, h: 600 });
  });
});
