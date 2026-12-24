import { For, Show, type JSX } from "solid-js";
import type { Humor } from "./logic";

const LARANJA = "#D97757";
const OLHO = "#2b1a12";

const Z = (p: { x: number; y: number; d: number }) => (
  <g class="cz" style={{ "animation-delay": `${p.d}s` }}>
    <rect x={p.x} y={p.y} width="3" height="0.8" />
    <rect x={p.x + 1.4} y={p.y + 0.8} width="0.8" height="0.8" />
    <rect x={p.x + 0.7} y={p.y + 1.5} width="0.8" height="0.8" />
    <rect x={p.x} y={p.y + 2.2} width="3" height="0.8" />
  </g>
);

const Brilho = (p: { x: number; y: number; d: number; cor: string }) => (
  <g class="cb" style={{ "animation-delay": `${p.d}s`, "transform-origin": `${p.x + 1}px ${p.y + 1}px` }} fill={p.cor}>
    <rect x={p.x + 0.7} y={p.y} width="0.6" height="2" />
    <rect x={p.x} y={p.y + 0.7} width="2" height="0.6" />
  </g>
);

/**
 * Clawd, the Claude Code mascot (the same 16×10 pixel drawing as the Orquestra), with one little
 * scene per state. Only transforms and opacity move (compositor).
 */
export function Clawd(p: { humor: Humor; tamanho?: number }): JSX.Element {
  const w = () => p.tamanho ?? 56;
  const feliz = () => p.humor === "feliz";
  const dorme = () => p.humor === "dormindo";
  return (
    <svg class={`clawd2 h-${p.humor}`} width={w()} height={w() * (20 / 28)} viewBox="0 0 28 20" shape-rendering="crispEdges" aria-hidden="true">
      <Show when={p.humor === "rodando"}>
        <g class="cvel" fill="rgba(255,255,255,.55)">
          <rect x="1" y="10" width="3" height="0.6" />
          <rect x="0" y="12.5" width="4" height="0.6" />
          <rect x="1.5" y="15" width="2.5" height="0.6" />
        </g>
      </Show>
      <g class="ccorpo">
        <g transform="translate(6 8)" fill={LARANJA}>
          <rect x="2" y="0" width="12" height="8" />
          <rect class="cbraco-e" x="0" y="3" width="2" height="2" />
          <rect class="cbraco-d" x="14" y="3" width="2" height="2" />
          <g class="cpernas-a">
            <rect x="3" y="8" width="1" height="2" />
            <rect x="10" y="8" width="1" height="2" />
          </g>
          <g class="cpernas-b">
            <rect x="5" y="8" width="1" height="2" />
            <rect x="12" y="8" width="1" height="2" />
          </g>
          <g class="colhos" fill={OLHO}>
            <Show
              when={feliz()}
              fallback={
                <>
                  <rect class="colho" classList={{ fechado: dorme() }} x="4" y="2" width="1" height="2" />
                  <rect class="colho" classList={{ fechado: dorme() }} x="11" y="2" width="1" height="2" />
                </>
              }
            >
              <rect x="3.5" y="3" width="1" height="1" />
              <rect x="4.5" y="2" width="1" height="1" />
              <rect x="5.5" y="3" width="1" height="1" />
              <rect x="9.5" y="3" width="1" height="1" />
              <rect x="10.5" y="2" width="1" height="1" />
              <rect x="11.5" y="3" width="1" height="1" />
            </Show>
          </g>
        </g>
        <Show when={p.humor === "lendo"}>
          <g class="clivro">
            <rect x="9" y="13" width="10" height="4" fill="#3b82f6" />
            <rect x="9.6" y="13.4" width="4.2" height="3" fill="#f4f4f5" />
            <rect x="14.2" y="13.4" width="4.2" height="3" fill="#f4f4f5" />
            <rect x="10.3" y="14.2" width="2.8" height="0.4" fill="#a1a1aa" />
            <rect x="10.3" y="15.2" width="2.8" height="0.4" fill="#a1a1aa" />
            <rect x="14.9" y="14.2" width="2.8" height="0.4" fill="#a1a1aa" />
          </g>
        </Show>
        <Show when={p.humor === "testando"}>
          <g class="clupa">
            <rect x="19" y="10" width="4" height="0.8" fill="#a78bfa" />
            <rect x="19" y="13.2" width="4" height="0.8" fill="#a78bfa" />
            <rect x="18.2" y="10.8" width="0.8" height="2.4" fill="#a78bfa" />
            <rect x="23" y="10.8" width="0.8" height="2.4" fill="#a78bfa" />
            <rect x="19" y="10.8" width="4" height="2.4" fill="rgba(167,139,250,.25)" />
            <rect x="23.6" y="14" width="1" height="1" fill="#a78bfa" />
            <rect x="24.4" y="14.8" width="1" height="1" fill="#a78bfa" />
          </g>
        </Show>
      </g>
      <Show when={p.humor === "escrevendo"}>
        <rect x="22" y="14" width="6" height="5" fill="#f4f4f5" />
        <rect class="clinha" x="23" y="15.6" width="4" height="0.5" fill="#34d399" />
        <rect class="clinha l2" x="23" y="17.2" width="2.8" height="0.5" fill="#34d399" />
        <g class="clapis">
          <rect x="24.6" y="9.6" width="1.2" height="4.4" fill="#fbbf24" />
          <rect x="24.6" y="9" width="1.2" height="0.8" fill="#f87171" />
          <rect x="24.9" y="14" width="0.6" height="0.7" fill={OLHO} />
        </g>
      </Show>
      <Show when={p.humor === "pensando"}>
        <g fill="rgba(255,255,255,.85)">
          <For each={[0, 1, 2]}>{(i) => <rect class="cponto" style={{ "animation-delay": `${i * 0.25}s` }} x={18 + i * 2.5} y="3" width="1.4" height="1.4" />}</For>
        </g>
      </Show>
      <Show when={p.humor === "esperando"}>
        <g class="cexcl" fill="#fbbf24">
          <rect x="13.3" y="0" width="1.4" height="3.6" />
          <rect x="13.3" y="4.4" width="1.4" height="1.4" />
        </g>
      </Show>
      <Show when={p.humor === "ajudante"}>
        <g class="cajuda" fill="#f472b6">
          <rect x="22.5" y="13" width="5" height="3.4" />
          <rect x="23.2" y="16.4" width="0.6" height="1.2" />
          <rect x="26.2" y="16.4" width="0.6" height="1.2" />
          <rect x="23.5" y="14" width="0.6" height="0.9" fill={OLHO} />
          <rect x="25.9" y="14" width="0.6" height="0.9" fill={OLHO} />
        </g>
      </Show>
      <Show when={feliz()}>
        <Brilho x={3} y={3} d={0} cor="#fbbf24" />
        <Brilho x={22} y={2} d={0.4} cor="#34d399" />
        <Brilho x={24} y={10} d={0.8} cor="#60a5fa" />
        <Brilho x={1} y={11} d={1.2} cor="#f472b6" />
      </Show>
      <Show when={dorme()}>
        <g fill="rgba(255,255,255,.75)">
          <Z x={20} y={5} d={0} />
          <Z x={22.5} y={2} d={1} />
        </g>
      </Show>
    </svg>
  );
}
