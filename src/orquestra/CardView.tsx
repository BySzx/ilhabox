import { createSignal, onCleanup, onMount, Show, type JSX } from "solid-js";
import { Clawd } from "./Clawd";
import { call } from "../lib/ipc";
import { SPHASE_LABEL, type Session } from "./status";
import { addCard, adoptExternal, dismissExternal, autoresume, autostart, createdBy, doc, KIND_NAME, removeCard, restoreAction, updateCard, type Card } from "./store";
import { PortalBody } from "./PortalCard";
import { fila, filaLabel } from "./fila";
import { TermHandle, type TermState } from "./Term";

type Props = {
  card: Card;
  session: Session | undefined;
  focused: boolean;
  onFocus: () => void;
  onLinkStart: (e: PointerEvent) => void;
};

/** Drags a value pair in world units (screen delta / zoom). */
function drag(e: PointerEvent, from: { x: number; y: number }, apply: (x: number, y: number) => void): void {
  e.preventDefault();
  e.stopPropagation();
  const el = e.currentTarget as HTMLElement;
  el.setPointerCapture(e.pointerId);
  const sx = e.clientX, sy = e.clientY, z = doc.view.z;
  const move = (m: PointerEvent) => apply(from.x + (m.clientX - sx) / z, from.y + (m.clientY - sy) / z);
  const up = () => {
    el.removeEventListener("pointermove", move);
    el.removeEventListener("pointerup", up);
  };
  el.addEventListener("pointermove", move);
  el.addEventListener("pointerup", up);
}

export function CardView(p: Props): JSX.Element {
  let body!: HTMLDivElement;
  const [state, setState] = createSignal<TermState>("parado");
  const [err, setErr] = createSignal("");
  const external = () => p.card.kind === "externo";
  const note = () => p.card.kind === "nota";
  const portal = () => p.card.kind === "portal";
  let h: TermHandle | undefined;

  onMount(async () => {
    if (external() || note() || portal()) return;
    h = new TermHandle(p.card, (s, info) => {
      setState(s);
      setErr(info ?? "");
      // remember it, so it comes back by itself next time the Ilha opens
      const running = s === "rodando";
      if ((p.card.running ?? false) !== running && (s === "rodando" || s === "encerrado" || s === "erro")) updateCard(p.card.id, { running });
    });
    h.mount(body);
    if (await h.attach()) return;
    setState("parado");
    if (autoresume.delete(p.card.id)) void h.start(true);
    else if (autostart.delete(p.card.id)) void h.start(false);
    else {
      const r = restoreAction(p.card);
      if (r) void h.start(r === "resume");
    }
  });
  onCleanup(() => h?.dispose());

  const startNew = () => {
    if (p.card.kind === "claude") updateCard(p.card.id, { session: crypto.randomUUID() });
    void h?.start(false);
  };
  const resume = () => void h?.start(true);
  const close = () => {
    if (!external() && state() === "rodando" && !confirm(`Encerrar o agente "${p.card.name}"?`)) return;
    if (external()) dismissExternal(p.card); // closed by the user: the next hook must not bring it back
    // its tester (answers only to it) goes too
    for (const id of [...createdBy(doc.cards, p.card.id), p.card.id]) {
      void call("pty_kill", { id }).catch(() => undefined);
      removeCard(id);
    }
  };
  const ownerName = () => doc.cards.find((c) => c.id === p.card.owner)?.name ?? "Maestro";

  const phase = () => p.session?.phase ?? (state() === "rodando" ? "idle" : "idle");
  const dot = () => {
    if (state() === "erro") return "erro";
    if (!external() && state() !== "rodando") return "parado";
    if (!p.session) return "ativo";
    return phase();
  };
  const label = () => {
    if (state() === "erro") return "Erro";
    if (!external() && state() === "encerrado") return "Encerrado";
    if (!external() && state() === "parado") return "Parado";
    if (!p.session) return external() ? "Sem eventos" : "Ativo";
    return SPHASE_LABEL[phase()];
  };

  const noteView = (): JSX.Element => (
    <div
      class="ocard note"
      classList={{ focused: p.focused }}
      style={{ transform: `translate(${p.card.x}px, ${p.card.y}px)`, width: `${p.card.w}px`, height: `${p.card.h}px` }}
      onPointerDown={(e) => {
        // never let a click inside a card reach the canvas background (it captures the pointer to pan)
        e.stopPropagation();
        p.onFocus();
      }}
      data-card={p.card.id}
    >
      <div class="card-top" onPointerDown={(e) => { p.onFocus(); drag(e, { x: p.card.x, y: p.card.y }, (x, y) => updateCard(p.card.id, { x, y })); }}>
        <input class="card-name" value={p.card.name} onPointerDown={(e) => e.stopPropagation()} onChange={(e) => updateCard(p.card.id, { name: e.currentTarget.value.trim() || p.card.name })} />
        <button class="card-x" title="Apagar nota" onPointerDown={(e) => e.stopPropagation()} onClick={() => removeCard(p.card.id)}>✕</button>
      </div>
      <textarea
        class="note-text"
        value={p.card.text ?? ""}
        placeholder="Escreva aqui…"
        onPointerDown={(e) => e.stopPropagation()}
        onInput={(e) => updateCard(p.card.id, { text: e.currentTarget.value })}
      />
      <button class="card-link" title="Arraste até outro cartão para ligar" onPointerDown={(e) => { e.stopPropagation(); p.onLinkStart(e); }} />
      <div class="card-resize" onPointerDown={(e) => drag(e, { x: p.card.w, y: p.card.h }, (w, hh) => updateCard(p.card.id, { w: Math.max(200, w), h: Math.max(120, hh) }))} />
    </div>
  );

  const portalView = (): JSX.Element => (
    <div
      class="ocard portal-card"
      classList={{ focused: p.focused }}
      style={{ transform: `translate(${p.card.x}px, ${p.card.y}px)`, width: `${p.card.w}px`, height: `${p.card.h}px` }}
      onPointerDown={(e) => {
        e.stopPropagation();
        p.onFocus();
      }}
      data-card={p.card.id}
    >
      <div class="card-top" onPointerDown={(e) => { p.onFocus(); drag(e, { x: p.card.x, y: p.card.y }, (x, y) => updateCard(p.card.id, { x, y })); }}>
        <span class="card-kind mono">🌐</span>
        <input class="card-name" value={p.card.name} onPointerDown={(e) => e.stopPropagation()} onChange={(e) => updateCard(p.card.id, { name: e.currentTarget.value.trim() || p.card.name })} />
        <span class="card-state mono">ligue a um agente pelo ●</span>
        <button
          class="card-x"
          title="Fechar portal"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => {
            void call("portal_close", { id: p.card.id }).catch(() => undefined);
            if (p.card.device === "android") void call("android_close", { id: p.card.id }).catch(() => undefined);
            removeCard(p.card.id);
          }}
        >
          ✕
        </button>
      </div>
      <PortalBody card={p.card} />
      <button class="card-link" title="Arraste até um agente para ele poder usar este portal" onPointerDown={(e) => { e.stopPropagation(); p.onLinkStart(e); }} />
      <div class="card-resize" onPointerDown={(e) => drag(e, { x: p.card.w, y: p.card.h }, (w, hh) => updateCard(p.card.id, { w: Math.max(260, w), h: Math.max(260, hh) }))} />
    </div>
  );

  if (note()) return noteView();
  if (portal()) return portalView();

  return (
    <div
      class="ocard"
      classList={{ focused: p.focused, maestro: p.card.role === "maestro", waiting: phase() === "waiting", external: external() }}
      style={{ transform: `translate(${p.card.x}px, ${p.card.y}px)`, width: `${p.card.w}px`, height: `${p.card.h}px` }}
      onPointerDown={(e) => {
        // never let a click inside a card reach the canvas background (it captures the pointer to pan)
        e.stopPropagation();
        p.onFocus();
      }}
      data-card={p.card.id}
    >
      <div class="card-top" onPointerDown={(e) => { p.onFocus(); drag(e, { x: p.card.x, y: p.card.y }, (x, y) => updateCard(p.card.id, { x, y })); }}>
        <Show when={p.card.kind === "claude" || external()} fallback={<span class="card-kind mono">{p.card.kind === "codex" ? "CX" : ">_"}</span>}>
          <Clawd size={13} mood={phase() === "done" ? "happy" : phase() === "idle" ? "look" : phase() === "waiting" ? "look" : "busy"} />
        </Show>
        <input
          class="card-name"
          value={p.card.name}
          onPointerDown={(e) => e.stopPropagation()}
          onChange={(e) => updateCard(p.card.id, { name: e.currentTarget.value.trim() || p.card.name })}
        />
        <Show
          when={p.card.role !== "testador"}
          fallback={<span class="card-role mono testador" title="Responde só a quem o criou; só testes">TESTADOR</span>}
        >
          <button
            class="card-role mono"
            title="Trocar papel"
            onPointerDown={(e) => e.stopPropagation()}
            onClick={() => updateCard(p.card.id, { role: p.card.role === "maestro" ? "trabalhador" : "maestro" })}
          >
            {p.card.role === "maestro" ? "♛ MAESTRO" : "TRABALHADOR"}
          </button>
        </Show>
        <span class={`card-dot s-${dot()}`} />
        <span class="card-state mono">{label()}</span>
        <Show when={filaLabel(fila[p.card.id])}>
          <button
            class="card-fila mono"
            title="Mensagens esperando este agente ficar livre. Clique para cancelar."
            onPointerDown={(e) => e.stopPropagation()}
            onClick={() => {
              if (confirm(`Cancelar as mensagens que esperam por "${p.card.name}"?`)) void call("orq_fila_limpar", { card: p.card.id }).catch(() => undefined);
            }}
          >
            {filaLabel(fila[p.card.id])} ✕
          </button>
        </Show>
        <button class="card-x" title="Fechar" onPointerDown={(e) => e.stopPropagation()} onClick={close}>✕</button>
      </div>
      <div class="card-sub mono">
        <span>{KIND_NAME[p.card.kind]}</span>
        <Show when={p.card.model || p.card.effort}>
          <span class="card-model">{[p.card.model, p.card.effort && `esforço ${p.card.effort}`].filter(Boolean).join(" · ")}</span>
        </Show>
        <Show when={p.card.mode && p.card.mode !== "normal"}>
          <span class="card-mode" classList={{ auto: p.card.mode === "auto" }} title="Modo de permissão deste agente">
            {p.card.mode === "auto" ? "modo auto" : "só planeja"}
          </span>
        </Show>
        <Show when={p.card.allow?.length}>
          <span class="card-allow" title="Pode usar sem pedir aprovação a cada chamada">pode usar: {(p.card.allow ?? []).map((a) => a.replace(/^mcp__/, "")).join(", ")}</span>
        </Show>
        <Show when={p.card.owner}>
          <span class="card-owner">{p.card.role === "testador" ? `testador de ${ownerName()}` : `criado por ${ownerName()}`}</span>
        </Show>
        <span class="card-cwd" title={p.card.cwd || p.session?.cwd}>{p.card.cwd || p.session?.cwd || "~"}</span>
      </div>
      <Show
        when={!external()}
        fallback={
          <div class="card-external">
            <div class="card-title">{p.session?.title || "Sessão do Claude Code aberta fora do canvas"}</div>
            <div class="dim mono">{p.session?.detail}</div>
            <p class="dim">Só visualização: este Claude roda num terminal fora da Orquestra.</p>
            <Show when={p.card.session}>
              <button
                class="btn primary card-adopt"
                onClick={() => {
                  if (!confirm("Feche esse Claude no terminal antigo antes (senão a mesma conversa fica aberta em dois lugares).\n\nJá fechou? Trazer para o canvas agora?")) return;
                  const c = adoptExternal(p.card, crypto.randomUUID());
                  if (!c) return;
                  autoresume.add(c.id);
                  removeCard(p.card.id);
                  addCard(c);
                }}
              >
                Trazer para o canvas
              </button>
            </Show>
          </div>
        }
      >
        <div class="card-body" ref={body} onPointerDown={(e) => e.stopPropagation()} onClick={() => h?.focus()} />
        <Show when={state() === "parado" || state() === "encerrado" || state() === "erro"}>
          <div class="card-overlay">
            <Show when={err()}>
              <p class="card-err">{err()}</p>
            </Show>
            <div class="card-actions">
              <Show when={p.card.kind === "claude" && p.card.session && state() !== "erro"}>
                <button class="btn" onClick={resume}>Retomar conversa</button>
              </Show>
              <button class="btn primary" onClick={startNew}>{p.card.kind === "claude" ? "Nova conversa" : "Iniciar"}</button>
            </div>
          </div>
        </Show>
      </Show>
      <button class="card-link" title="Arraste até outro cartão para ligar" onPointerDown={(e) => { e.stopPropagation(); p.onLinkStart(e); }} />
      <div class="card-resize" onPointerDown={(e) => drag(e, { x: p.card.w, y: p.card.h }, (w, hh) => updateCard(p.card.id, { w: Math.max(320, w), h: Math.max(200, hh) }))} />
    </div>
  );
}
