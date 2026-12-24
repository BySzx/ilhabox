import { describe, expect, it } from "vitest";
import { desde, fonteQueCabe, ordenar, textoDaTela, type Cartao } from "./logic";

const c = (id: string, fase: Cartao["fase"], papel?: string): Cartao => ({ id, nome: id, tipo: "claude", papel, fase, detalhe: "", fila: 0, vivo: true });

describe("orquestra remoto", () => {
  it("quem espera vem primeiro, o maestro na frente do grupo", () => {
    const l = ordenar([c("a", "pronto"), c("b", "trabalhando", "trabalhador"), c("m", "trabalhando", "maestro"), c("e", "esperando"), c("x", "encerrado")]);
    expect(l.map((x) => x.id)).toEqual(["e", "m", "b", "a", "x"]);
  });

  it("tempo desde", () => {
    const now = 10 * 3600_000;
    expect(desde(now - 20_000, now)).toBe("agora");
    expect(desde(now - 5 * 60_000, now)).toBe("há 5 min");
    expect(desde(now - 125 * 60_000, now)).toBe("há 2 h 5 min");
    expect(desde(null, now)).toBe("");
  });

  it("fonte que cabe na largura", () => {
    expect(fonteQueCabe(840, 120)).toBe(11.6);
    expect(fonteQueCabe(380, 120)).toBe(7);
    expect(fonteQueCabe(2000, 80)).toBe(15);
  });

  it("texto legível da tela", () => {
    const t = textoDaTela([
      { texto: "linha que quebr", continua: false },
      { texto: "ou no meio   ", continua: true },
      { texto: "", continua: false },
      { texto: "", continua: false },
      { texto: "fim", continua: false },
      { texto: "   ", continua: false },
    ]);
    expect(t).toBe("linha que quebrou no meio\n\nfim");
  });

  it("molduras do Claude Code ficam curtas no texto", () => {
    const t = textoDaTela([
      { texto: "╭" + "─".repeat(60) + "╮", continua: false },
      { texto: "│ Do you want to proceed?" + " ".repeat(30) + "│", continua: false },
      { texto: "╰" + "─".repeat(60) + "╯", continua: false },
    ]);
    expect(t).toBe("────────────\n│ Do you want to proceed?\n────────────");
  });
});

import { agora, agrupar, md, pedido, type Item } from "./logic";

describe("conversa", () => {
  const p = (verbo: string, alvo: string, tipo: "ler" | "rodar" = "ler"): Item => ({ t: "passo", tipo, verbo, alvo, ts: "" });

  it("agrupa passos repetidos", () => {
    const g = agrupar([p("Leu", "a"), p("Leu", "b"), p("Leu", "c"), { t: "claude", texto: "x", ts: "" }, p("Leu", "d"), p("Rodou", "npm", "rodar")]);
    expect(g.map((x) => x.t)).toEqual(["grupo", "claude", "passo", "passo"]);
  });

  it("o que o Clawd está fazendo", () => {
    expect(agora("trabalhando", [p("Rodou", "npm run render", "rodar")])).toEqual({ humor: "rodando", texto: "Rodando um comando" });
    expect(agora("trabalhando", [{ t: "voce", texto: "oi", ts: "" }]).humor).toBe("pensando");
    expect(agora("esperando", []).humor).toBe("esperando");
    expect(agora("parado", []).humor).toBe("dormindo");
    expect(pedido([p("Rodou", "npm test", "rodar")])).toBe("Quer rodar: npm test");
  });

  it("markdown seguro", () => {
    expect(md("## Feito\n- **ok** <b>\n- `x`\n\nfim")).toBe("<h4>Feito</h4><ul><li><b>ok</b> &lt;b&gt;</li><li><code>x</code></li></ul><p>fim</p>");
    expect(md("a\n```ts\nconst a = 1 < 2;\n```\nb")).toBe("<p>a</p><pre>const a = 1 &lt; 2;</pre><p>b</p>");
  });
});
