// @vitest-environment node
import { describe, expect, it } from "vitest";
import { fila, filaLabel, setFila } from "./fila";

describe("fila de mensagens por cartão", () => {
  it("guarda o número por cartão e nunca negativo", () => {
    setFila("a", 2);
    setFila("b", -3);
    expect(fila.a).toBe(2);
    expect(fila.b).toBe(0);
  });
  it("rótulo do cartão", () => {
    expect(filaLabel(0)).toBe("");
    expect(filaLabel(undefined)).toBe("");
    expect(filaLabel(1)).toBe("✉ 1 na fila");
    expect(filaLabel(3)).toBe("✉ 3 na fila");
  });
});
