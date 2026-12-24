import { ChevronLeft, MessageSquare, Minus, Monitor, Plus, Send, SquareTerminal, Text } from "lucide-solid";
import { createMemo, createSignal, For, onCleanup, onMount, Show, type JSX } from "solid-js";
import { abrirOrquestra, buscar, cartaoInicial, fluxo, mensagem, ponte, tecla, token } from "./api";
import { Clawd } from "./Clawd";
import { Conversa } from "./Conversa";
import { desde, FASE_NOME, humorDaFase, ordenar, papelNome, pedido, TECLAS, type Aviso, type Cartao, type Estado, type Item } from "./logic";
import { Tela, type Modo } from "./Tela";

type Conexao = "conectando" | "ok" | "caiu" | "negado";

const ler = <T,>(k: string, padrao: T): T => {
  try {
    const v = localStorage.getItem(k);
    return v === null ? padrao : (JSON.parse(v) as T);
  } catch {
    return padrao;
  }
};
const gravar = (k: string, v: unknown) => {
  try {
    localStorage.setItem(k, JSON.stringify(v));
  } catch {
    /* sem armazenamento */
  }
};

export function App(): JSX.Element {
  const [estado, setEstado] = createSignal<Estado | null>(null);
  const [conexao, setConexao] = createSignal<Conexao>(token ? "conectando" : "negado");
  const [aberto, setAberto] = createSignal(cartaoInicial);
  const [aviso, setAviso] = createSignal<Aviso | null>(null);
  const [nota, setNota] = createSignal("");
  const [agora, setAgora] = createSignal(Date.now());

  const avisar = (t: string) => {
    setNota(t);
    window.setTimeout(() => setNota((x) => (x === t ? "" : x)), 3500);
  };

  (window as unknown as { __voltar?: () => boolean }).__voltar = () => {
    if (!aberto()) return false;
    setAberto("");
    return true;
  };

  onMount(() => {
    const relogio = window.setInterval(() => setAgora(Date.now()), 30_000);
    let es: EventSource | undefined;
    let tentar = 0;
    const ligar = () => {
      if (!token) return;
      es = fluxo("/remoto/eventos");
      es.addEventListener("estado", (e) => {
        setEstado(JSON.parse((e as MessageEvent<string>).data) as Estado);
        setConexao("ok");
      });
      es.addEventListener("aviso", (e) => {
        const a = JSON.parse((e as MessageEvent<string>).data) as Aviso;
        if (a.cartao && a.cartao === aberto()) return;
        setAviso(a);
        window.setTimeout(() => setAviso((x) => (x?.ts === a.ts ? null : x)), 8000);
      });
      es.onerror = () => {
        if (es?.readyState !== EventSource.CLOSED) return setConexao("caiu");
        es.close();
        void fetch("/remoto/estado", { headers: { Authorization: `Bearer ${token}` } }).then(
          (r) => {
            if (r.status === 401) return setConexao("negado");
            setConexao("caiu");
            tentar = window.setTimeout(ligar, 3000);
          },
          () => {
            setConexao("caiu");
            tentar = window.setTimeout(ligar, 3000);
          },
        );
      };
    };
    ligar();
    onCleanup(() => {
      es?.close();
      window.clearInterval(relogio);
      window.clearTimeout(tentar);
    });
  });

  const lista = createMemo(() => ordenar(estado()?.cartoes ?? []));
  const atual = createMemo(() => estado()?.cartoes.find((c) => c.id === aberto()) ?? null);

  return (
    <div class="app">
      <Show
        when={aberto()}
        fallback={
          <>
            <header class="topo">
              <Show when={ponte?.voltar}>
                <button class="icone" aria-label="Voltar para os PCs" onClick={() => ponte?.voltar?.()}>
                  <ChevronLeft size={22} />
                </button>
              </Show>
              <div class="titulo">
                <b>{estado()?.pc ?? "Orquestra"}</b>
                <span class="sub">{estado() ? `${estado()!.app} v${estado()!.versao}` : ""}</span>
              </div>
              <span class="grow" />
              <span class="conexao" classList={{ [conexao()]: true }}>
                {conexao() === "ok" ? "conectado" : conexao() === "conectando" ? "conectando…" : conexao() === "negado" ? "não pareado" : "sem conexão"}
              </span>
            </header>
            <main class="lista">
              <Show when={conexao() === "negado"}>
                <div class="vazio">
                  Este celular não está pareado com este PC. Volte para a lista de PCs e pareie de novo com um código dos Ajustes.
                </div>
              </Show>
              <Show when={estado() && !estado()!.orquestra}>
                <div class="faixa">
                  <Monitor size={18} />
                  <span>A Orquestra está fechada no PC. Abrir retoma os agentes que estavam rodando.</span>
                  <button class="btn" onClick={() => void abrirOrquestra().then(() => avisar("Abrindo no PC…"), (e: Error) => avisar(e.message))}>
                    Abrir no PC
                  </button>
                </div>
              </Show>
              <Show when={estado() && !lista().length && !estado()!.fora.length}>
                <div class="vazio">Nenhum agente na Orquestra deste PC.</div>
              </Show>
              <For each={lista()}>
                {(c) => (
                  <button class="cartao" classList={{ [c.fase]: true }} onClick={() => setAberto(c.id)}>
                    <div class="linha">
                      <Clawd humor={humorDaFase(c.fase)} tamanho={42} />
                      <b class="nome">{c.nome || "Agente"}</b>
                      <Show when={papelNome(c.papel)}>
                        <span class="papel">{papelNome(c.papel)}</span>
                      </Show>
                      <span class="grow" />
                      <span class="fase">{FASE_NOME[c.fase]}</span>
                    </div>
                    <Show when={c.detalhe}>
                      <div class="detalhe">{c.detalhe}</div>
                    </Show>
                    <div class="linha meta">
                      <span>{desde(c.desde, agora())}</span>
                      <Show when={c.fila > 0}>
                        <span class="fila">{c.fila} na fila</span>
                      </Show>
                    </div>
                  </button>
                )}
              </For>
              <Show when={estado()?.fora.length}>
                <h3>Fora da Orquestra</h3>
                <For each={estado()!.fora}>
                  {(f) => (
                    <div class="cartao fora" classList={{ [f.fase]: true }}>
                      <div class="linha">
                        <b class="nome">Claude · {f.projeto || "sem pasta"}</b>
                        <span class="grow" />
                        <span class="fase">{FASE_NOME[f.fase]}</span>
                      </div>
                      <Show when={f.detalhe}>
                        <div class="detalhe">{f.detalhe}</div>
                      </Show>
                      <div class="linha meta">
                        <span>{desde(f.desde, agora())} · só acompanhamento: não roda dentro da Orquestra</span>
                      </div>
                    </div>
                  )}
                </For>
              </Show>
            </main>
          </>
        }
      >
        <Show when={atual()} fallback={<Sumiu voltar={() => setAberto("")} />}>
          {(c) => <Detalhe cartao={c()} voltar={() => setAberto("")} avisar={avisar} agora={agora()} />}
        </Show>
      </Show>

      <Show when={aviso()}>
        {(a) => (
          <button
            class="toast"
            classList={{ esperando: a().tipo === "esperando" }}
            onClick={() => {
              if (a().cartao) setAberto(a().cartao);
              setAviso(null);
            }}
          >
            <b>{a().quem}</b>
            <span>{a().texto}</span>
          </button>
        )}
      </Show>
      <Show when={nota()}>
        <div class="nota">{nota()}</div>
      </Show>
    </div>
  );
}

function Sumiu(props: { voltar: () => void }): JSX.Element {
  return (
    <div class="app">
      <header class="topo">
        <button class="icone" aria-label="Voltar" onClick={() => props.voltar()}>
          <ChevronLeft size={22} />
        </button>
        <div class="titulo">
          <b>Agente</b>
        </div>
      </header>
      <div class="vazio">Esse agente não está mais na Orquestra.</div>
    </div>
  );
}

function Detalhe(props: { cartao: Cartao; voltar: () => void; avisar: (t: string) => void; agora: number }): JSX.Element {
  const c = () => props.cartao;
  const claude = c().tipo === "claude";
  const salvo = ler<Modo>("modo", "conversa");
  const [modo, setModo] = createSignal<Modo>(claude ? salvo : salvo === "terminal" ? "terminal" : "texto");
  const [conv, setConv] = createSignal<{ itens: Item[]; achou: boolean; v: string }>({ itens: [], achou: true, v: "" });
  onMount(() => {
    if (!claude) return;
    let parar = false;
    let espera = 0;
    const puxar = async () => {
      if (parar) return;
      if (document.visibilityState === "visible") {
        try {
          const r = await buscar<{ achou: boolean; igual?: boolean; v?: string; itens?: Item[] }>(`/remoto/conversa?id=${encodeURIComponent(c().id)}&v=${encodeURIComponent(conv().v)}`);
          if (!r.achou) setConv({ itens: [], achou: false, v: "" });
          else if (!r.igual) setConv({ itens: r.itens ?? [], achou: true, v: r.v ?? "" });
        } catch {
          /* sem conexão: tenta de novo */
        }
      }
      espera = window.setTimeout(() => void puxar(), 2000);
    };
    void puxar();
    onCleanup(() => {
      parar = true;
      window.clearTimeout(espera);
    });
  });
  const [zoom, setZoom] = createSignal<number>(ler("zoom", 1));
  const [envio, setEnvio] = createSignal<"mensagem" | "digitar">(c().tipo === "claude" ? "mensagem" : "digitar");
  const [texto, setTexto] = createSignal("");
  const [vivo, setVivo] = createSignal(c().vivo);
  const temTela = () => c().vivo || c().fase === "encerrado";

  const trocarModo = (m: Modo) => {
    setModo(m);
    gravar("modo", m);
  };
  const mudarZoom = (d: number) => {
    const z = Math.max(0.6, Math.min(2.2, Math.round((zoom() + d) * 10) / 10));
    setZoom(z);
    gravar("zoom", z);
  };
  const apertar = (dados: string) => void tecla(c().id, dados).catch((e: Error) => props.avisar(e.message));
  const mandar = () => {
    const t = texto().trim();
    if (!t) return;
    const feito = envio() === "mensagem" ? mensagem(c().id, t) : tecla(c().id, `${t}\r`);
    void feito.then(
      () => {
        setTexto("");
        props.avisar(envio() === "mensagem" ? (c().fase === "trabalhando" ? "Na fila: o agente recebe quando terminar o que está fazendo" : "Enviado") : "Digitado no terminal");
      },
      (e: Error) => props.avisar(e.message),
    );
  };

  return (
    <div class="detalhe-tela">
      <header class="topo">
        <button class="icone" aria-label="Voltar" onClick={() => props.voltar()}>
          <ChevronLeft size={22} />
        </button>
        <div class="titulo">
          <b>{c().nome || "Agente"}</b>
          <span class="sub">
            {[papelNome(c().papel), FASE_NOME[c().fase]].filter(Boolean).join(" · ")}
            {c().fila > 0 ? ` · ${c().fila} na fila` : ""}
          </span>
        </div>
        <span class="grow" />
        <div class="seg">
          <Show when={claude}>
            <button classList={{ on: modo() === "conversa" }} aria-label="Ver a conversa" onClick={() => trocarModo("conversa")}>
              <MessageSquare size={16} />
            </button>
          </Show>
          <button classList={{ on: modo() === "texto" }} aria-label="Ver como texto" onClick={() => trocarModo("texto")}>
            <Text size={16} />
          </button>
          <button classList={{ on: modo() === "terminal" }} aria-label="Ver como terminal" onClick={() => trocarModo("terminal")}>
            <SquareTerminal size={16} />
          </button>
        </div>
        <Show when={modo() === "terminal"}>
          <button class="icone" aria-label="Diminuir" onClick={() => mudarZoom(-0.1)}>
            <Minus size={16} />
          </button>
          <button class="icone" aria-label="Aumentar" onClick={() => mudarZoom(0.1)}>
            <Plus size={16} />
          </button>
        </Show>
      </header>

      <Show when={c().fase === "esperando"}>
        <div class="aprovar">
          <span>{pedido(conv().itens) || c().detalhe || "O agente está esperando você responder."}</span>
          <div class="linha">
            <button class="btn verde" onClick={() => apertar("1")}>
              Sim
            </button>
            <button class="btn" onClick={() => apertar("2")}>
              Sim, sempre
            </button>
            <button class="btn vermelho" onClick={() => apertar("\x1b")}>
              Não
            </button>
          </div>
        </div>
      </Show>

      <Show
        when={modo() === "conversa"}
        fallback={
          <Show
            when={temTela()}
            fallback={
              <div class="vazio">
                Este terminal não está rodando agora. Abrir a Orquestra no PC retoma os agentes que estavam rodando.
                <button class="btn" onClick={() => void abrirOrquestra().then(() => props.avisar("Abrindo no PC…"), (e: Error) => props.avisar(e.message))}>
                  Abrir no PC
                </button>
              </div>
            }
          >
            <Tela id={c().id} modo={modo()} zoom={zoom()} onVivo={setVivo} />
          </Show>
        }
      >
        <Conversa itens={conv().itens} achou={conv().achou} fase={c().fase} desde={c().desde} agoraMs={props.agora} />
      </Show>

      <Show when={vivo() && c().vivo}>
        <div class="teclas">
          <For each={TECLAS}>{(k) => <button onClick={() => apertar(k.dados)}>{k.nome}</button>}</For>
        </div>
        <div class="entrada">
          <div class="seg pequeno">
            <button classList={{ on: envio() === "mensagem" }} onClick={() => setEnvio("mensagem")}>
              Mensagem
            </button>
            <button classList={{ on: envio() === "digitar" }} onClick={() => setEnvio("digitar")}>
              Digitar
            </button>
          </div>
          <textarea
            rows={1}
            placeholder={envio() === "mensagem" ? (c().papel === "maestro" ? "Tarefa ou recado pro Maestro…" : "Recado pro agente…") : "Vai direto no terminal, com Enter"}
            value={texto()}
            onInput={(e) => setTexto(e.currentTarget.value)}
          />
          <button class="enviar" aria-label="Enviar" disabled={!texto().trim()} onClick={mandar}>
            <Send size={18} />
          </button>
        </div>
      </Show>
    </div>
  );
}
