import { createEffect, createSignal, For, Match, on, Show, Switch, type JSX } from "solid-js";
import { Clawd } from "./Clawd";
import { agora, agrupar, desde, hora, md, nomeDoGrupo, type Fase, type Grupo, type Item } from "./logic";

const COR: Record<string, string> = { ler: "var(--ler)", editar: "var(--edit)", rodar: "var(--cmd)", testar: "var(--teste)", web: "var(--web)", agente: "var(--ajuda)", outro: "var(--dim)" };

function Passo(p: { verbo: string; alvo: string; tipo: string }): JSX.Element {
  return (
    <div class="t-item">
      <span class="t-pt" style={{ background: COR[p.tipo] }} />
      <div class="t-passo" style={{ color: COR[p.tipo] }}>
        {p.verbo} <span class="t-alvo">{p.alvo}</span>
      </div>
    </div>
  );
}

function Linha(p: { g: Grupo }): JSX.Element {
  const [aberto, setAberto] = createSignal(false);
  return (
    <Switch>
      <Match when={p.g.t === "voce" && p.g}>
        {(v) => (
          <div class="t-item">
            <span class="t-pt" style={{ background: "var(--claude)" }} />
            <div class="t-conteudo">
              <div class="t-quem voce">Você{hora(v().ts) ? ` · ${hora(v().ts)}` : ""}</div>
              <div class="t-voce">{v().texto}</div>
            </div>
          </div>
        )}
      </Match>
      <Match when={p.g.t === "claude" && p.g}>
        {(c) => (
          <div class="t-item">
            <span class="t-pt" style={{ background: "#fff" }} />
            <div class="t-cartao">
              <div class="t-cab">
                <b>Claude</b>
                <span>{hora(c().ts)}</span>
              </div>
              <div class="t-md" innerHTML={md(c().texto)} />
            </div>
          </div>
        )}
      </Match>
      <Match when={p.g.t === "passo" && p.g}>{(s) => <Passo verbo={s().verbo} alvo={s().alvo} tipo={s().tipo} />}</Match>
      <Match when={p.g.t === "grupo" && p.g}>
        {(g) => (
          <>
            <button class="t-item t-grupo" onClick={() => setAberto((x) => !x)}>
              <span class="t-pt" style={{ background: COR[g().tipo] }} />
              <div class="t-passo" style={{ color: COR[g().tipo] }}>
                {nomeDoGrupo(g().verbo, g().passos.length)} <span class="t-mais">{aberto() ? "▴" : "▾"}</span>
              </div>
            </button>
            <Show when={aberto()}>
              <For each={g().passos}>{(s) => <Passo verbo={s.verbo} alvo={s.alvo} tipo={s.tipo} />}</For>
            </Show>
          </>
        )}
      </Match>
    </Switch>
  );
}

/** The card's conversation as a colored timeline, with Clawd acting out what it is doing now. */
export function Conversa(p: { itens: Item[]; achou: boolean; fase: Fase; desde?: number | null; agoraMs: number }): JSX.Element {
  let rolo!: HTMLDivElement;
  const grupos = () => agrupar(p.itens);
  const vivo = () => agora(p.fase, p.itens);
  let colado = true;
  createEffect(
    on(
      () => [p.itens.length, p.fase],
      () => {
        if (colado) queueMicrotask(() => (rolo.scrollTop = rolo.scrollHeight));
      },
    ),
  );
  return (
    <div class="conversa" ref={rolo} onScroll={() => (colado = rolo.scrollHeight - rolo.scrollTop - rolo.clientHeight < 60)}>
      <Show when={p.achou} fallback={<div class="vazio">A conversa deste agente ainda não apareceu. Ela surge assim que ele trabalhar; enquanto isso, veja como texto ou terminal.</div>}>
        <div class="trilho">
          <For each={grupos()}>{(g) => <Linha g={g} />}</For>
          <div class="t-item t-agora">
            <div class="t-clawd">
              <Clawd humor={vivo().humor} tamanho={72} />
            </div>
            <div class="t-agora-txt" classList={{ [p.fase]: true }}>
              {vivo().texto}
              <Show when={p.fase === "trabalhando" && desde(p.desde, p.agoraMs)}>
                <span class="t-tempo"> · {desde(p.desde, p.agoraMs)}</span>
              </Show>
            </div>
          </div>
        </div>
      </Show>
    </div>
  );
}
