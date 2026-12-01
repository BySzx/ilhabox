import { Bot, Send, SquareTerminal } from "lucide-solid";
import { createMemo, createSignal, For, Show, type JSX } from "solid-js";
import { cmd } from "../../lib/api";
import { agentes, agentName, now, type Agente } from "../../lib/state";
import { feedback, note } from "../ui";

const FASE: Record<Agente["fase"], string> = { esperando: "Esperando você", trabalhando: "Trabalhando", pronto: "Pronto" };
const RAPIDAS = ["Pode continuar", "Sim", "Não", "Pare e me espere", "Resuma o que fez"];

const since = (t: number, at: number) => {
  const m = Math.floor((at - t) / 60000);
  return m < 1 ? "agora" : m < 60 ? `há ${m} min` : `há ${Math.floor(m / 60)} h${m % 60 ? ` ${m % 60} min` : ""}`;
};

export function Agentes(): JSX.Element {
  const [aberto, setAberto] = createSignal<Agente | null>(null);
  const [texto, setTexto] = createSignal("");
  const conta = createMemo(() => {
    const l = agentes().lista;
    return { esperando: l.filter((a) => a.fase === "esperando").length, trabalhando: l.filter((a) => a.fase === "trabalhando").length };
  });

  const enviar = (a: Agente, t: string) => {
    if (!t.trim()) return;
    void cmd("agente_mensagem", { cartao: a.cartao, texto: t.trim() }).then(() => {
      note(`Mandei para ${agentName(a)}`);
      setTexto("");
      setAberto(null);
    }, feedback);
  };

  return (
    <div class="agentes">
      <div class="ag-head">
        <div class="ag-count">
          <b class="amber">{conta().esperando}</b>
          <span class="dim">esperando você</span>
          <b class="green">{conta().trabalhando}</b>
          <span class="dim">trabalhando</span>
        </div>
        <button class="btn" onClick={() => void cmd("orquestra_abrir").then(() => note("Abrindo a Orquestra no PC"), feedback)}>
          <SquareTerminal size={16} /> {agentes().orquestra ? "Mostrar Orquestra" : "Abrir Orquestra"}
        </button>
      </div>
      <Show when={!agentes().hooks}>
        <div class="ag-warn">Ligue os avisos do Claude Code nos Ajustes do PC (seção Orquestra) para ver os agentes aqui.</div>
      </Show>
      <div class="ag-list">
        <For
          each={agentes().lista}
          fallback={
            <div class="ag-empty">
              <Bot size={40} />
              <b>Nenhum Claude Code rodando</b>
              <span class="dim">Quando um agente trabalhar no PC, ele aparece aqui e avisa quando terminar ou precisar de você.</span>
            </div>
          }
        >
          {(a) => (
            <div class={`ag-card ${a.fase}`}>
              <span class="ag-dot" />
              <div class="ag-main">
                <div class="ag-line">
                  <b>{agentName(a)}</b>
                  <Show when={a.nome && a.projeto}>
                    <span class="dim">{a.projeto}</span>
                  </Show>
                </div>
                <span class="ag-det">{a.detalhe || "—"}</span>
              </div>
              <div class="ag-side">
                <span class="ag-fase">{FASE[a.fase]}</span>
                <span class="dim mono">{since(a.fase === "trabalhando" ? a.inicio_tarefa : a.desde, now())}</span>
              </div>
              <Show when={a.cartao}>
                <button class="round ghost small" onClick={() => setAberto(a)} aria-label={`Mensagem para ${agentName(a)}`}>
                  <Send size={16} />
                </button>
              </Show>
            </div>
          )}
        </For>
      </div>

      <Show when={aberto()}>
        {(a) => (
          <div class="sheet-bg" onClick={() => setAberto(null)}>
            <div class="sheet ag-sheet" onClick={(e) => e.stopPropagation()}>
              <b>Mensagem para {agentName(a())}</b>
              <span class="dim">{a().detalhe}</span>
              <div class="ag-quick">
                <For each={RAPIDAS}>{(r) => <button class="btn ghost sm" onClick={() => enviar(a(), r)}>{r}</button>}</For>
              </div>
              <div class="ag-send">
                <input value={texto()} placeholder="Escreva uma mensagem…" onInput={(e) => setTexto(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && enviar(a(), texto())} />
                <button class="btn" disabled={!texto().trim()} onClick={() => enviar(a(), texto())}>
                  Enviar
                </button>
              </div>
              <span class="dim ag-hint">Entra na fila e é digitada quando o agente estiver pronto. Pedidos de permissão você aprova no PC.</span>
            </div>
          </div>
        )}
      </Show>
    </div>
  );
}
