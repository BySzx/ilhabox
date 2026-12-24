import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { createEffect, createSignal, onCleanup, onMount, Show, type JSX } from "solid-js";
import { fluxo } from "./api";
import { fonteQueCabe, textoDaTela } from "./logic";

export type Modo = "conversa" | "texto" | "terminal";

const dec = (b64: string): Uint8Array => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));

/** One card's terminal, live. Always parsed by a real xterm; "texto" shows it as wrapped, readable text. */
export function Tela(props: { id: string; modo: Modo; zoom: number; onVivo: (v: boolean) => void }): JSX.Element {
  let caixa!: HTMLDivElement;
  let rolo!: HTMLDivElement;
  let host!: HTMLDivElement;
  let pre!: HTMLPreElement;
  const [texto, setTexto] = createSignal("");
  const [conexao, setConexao] = createSignal<"abrindo" | "ok" | "caiu">("abrindo");
  const term = new Terminal({
    cols: 80,
    rows: 24,
    disableStdin: true,
    scrollback: 3000,
    fontFamily: '"JetBrains Mono Variable", "Cascadia Mono", ui-monospace, monospace',
    fontSize: 11,
    theme: { background: "#0e0e12", foreground: "#e8e8ec", cursor: "#D97757", selectionBackground: "#D9775755" },
  });

  const ajustar = () => {
    if (props.modo !== "terminal") return;
    term.options.fontSize = Math.round(fonteQueCabe(caixa.clientWidth - 12, term.cols) * props.zoom * 10) / 10;
  };

  let pendente = 0;
  const atualizarTexto = () => {
    if (props.modo !== "texto" || pendente) return;
    pendente = window.setTimeout(() => {
      pendente = 0;
      const b = term.buffer.active;
      const linhas: { texto: string; continua: boolean }[] = [];
      for (let i = Math.max(0, b.length - 600); i < b.length; i++) {
        const l = b.getLine(i);
        if (l) linhas.push({ texto: l.translateToString(true), continua: l.isWrapped });
      }
      const noFim = pre.scrollHeight - pre.scrollTop - pre.clientHeight < 40;
      setTexto(textoDaTela(linhas));
      if (noFim) queueMicrotask(() => (pre.scrollTop = pre.scrollHeight));
    }, 120);
  };

  // Claude Code draws inline from the top: follow the cursor line, not the bottom of the grid,
  // unless the user is scrolling around by hand.
  let mexeuEm = 0;
  const seguirCursor = () => {
    if (props.modo !== "terminal" || Date.now() - mexeuEm < 5000) return;
    const grade = host.querySelector<HTMLElement>(".xterm-screen");
    if (!grade) return;
    const linha = grade.clientHeight / term.rows;
    const y = (term.buffer.active.cursorY + 2) * linha + 6;
    rolo.scrollTop = Math.max(0, y - rolo.clientHeight);
  };
  const escrever = (dados: Uint8Array) =>
    term.write(dados, () => {
      atualizarTexto();
      seguirCursor();
    });

  onMount(() => {
    term.open(host);
    for (const ev of ["touchstart", "wheel"]) rolo.addEventListener(ev, () => (mexeuEm = Date.now()), { passive: true });
    const es = fluxo(`/remoto/terminal?id=${encodeURIComponent(props.id)}`);
    es.addEventListener("inicio", (e) => {
      const d = JSON.parse((e as MessageEvent<string>).data) as { b64: string; cols: number; rows: number; vivo: boolean };
      setConexao("ok");
      term.reset();
      term.resize(Math.max(20, d.cols), Math.max(5, d.rows));
      ajustar();
      escrever(dec(d.b64));
      props.onVivo(d.vivo);
      queueMicrotask(() => (pre.scrollTop = pre.scrollHeight));
    });
    es.addEventListener("dados", (e) => escrever(dec((JSON.parse((e as MessageEvent<string>).data) as { b64: string }).b64)));
    es.addEventListener("tamanho", (e) => {
      const d = JSON.parse((e as MessageEvent<string>).data) as { cols: number; rows: number };
      term.resize(Math.max(20, d.cols), Math.max(5, d.rows));
      ajustar();
    });
    es.addEventListener("fim", () => props.onVivo(false));
    es.onerror = () => setConexao("caiu");
    const ro = new ResizeObserver(ajustar);
    ro.observe(caixa);
    onCleanup(() => {
      es.close();
      ro.disconnect();
      window.clearTimeout(pendente);
      term.dispose();
    });
  });

  createEffect(() => {
    void props.zoom;
    if (props.modo === "terminal") requestAnimationFrame(() => {
      ajustar();
      term.scrollToBottom();
      mexeuEm = 0;
      seguirCursor();
    });
    else atualizarTexto();
  });

  return (
    <div class="tela" ref={caixa}>
      <div class="xterm-caixa" ref={rolo} classList={{ escondido: props.modo !== "terminal" }}>
        <div ref={host} />
      </div>
      <pre ref={pre} class="texto" classList={{ escondido: props.modo !== "texto" }}>
        {texto()}
      </pre>
      <Show when={conexao() !== "ok"}>
        <div class="tela-aviso">{conexao() === "abrindo" ? "Abrindo o terminal…" : "Sem conexão com o terminal. Tentando de novo…"}</div>
      </Show>
    </div>
  );
}
