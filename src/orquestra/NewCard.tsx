import { createSignal, For, Show, type JSX } from "solid-js";
import { autostart, doc, EFFORTS, KIND_NAME, MODELS, MODES, type Card, type CardKind, type Mode, type Role } from "./store";

type Props = {
  kinds: string[];
  onCancel: () => void;
  onCreate: (c: Omit<Card, "x" | "y" | "w" | "h">) => void;
};

export function NewCard(p: Props): JSX.Element {
  const recent = [...new Set(doc.cards.map((c) => c.cwd).filter(Boolean))].slice(0, 6);
  const [kind, setKind] = createSignal<CardKind>((p.kinds[0] as CardKind) ?? "cmd");
  const [cwd, setCwd] = createSignal(recent[0] ?? "");
  const [role, setRole] = createSignal<Role>(doc.cards.some((c) => c.role === "maestro") ? "trabalhador" : "maestro");
  const [name, setName] = createSignal("");
  // The Orquestra rules: the maestro plans on Opus, workers build on Sonnet
  const pick = (r: Role) => (r === "maestro" ? ["opus", "high"] : ["sonnet", "medium"]);
  const [model, setModel] = createSignal(pick(role())[0]);
  const [effort, setEffort] = createSignal(pick(role())[1]);
  const choose = (r: Role) => {
    setRole(r);
    setModel(pick(r)[0]);
    setEffort(pick(r)[1]);
  };
  const [mode, setMode] = createSignal<Mode>("normal");

  const submit = (e: Event) => {
    e.preventDefault();
    const id = crypto.randomUUID();
    const folder = cwd().trim().replace(/[\\/]+$/, "");
    autostart.add(id);
    p.onCreate({
      id,
      kind: kind(),
      cwd: folder,
      role: role(),
      name: name().trim() || (role() === "maestro" ? "Maestro" : `${KIND_NAME[kind()]} ${doc.cards.length + 1}`),
      session: kind() === "claude" ? crypto.randomUUID() : undefined,
      model: kind() === "claude" ? model() : undefined,
      effort: kind() === "claude" ? effort() : undefined,
      ...(kind() === "claude" && mode() !== "normal" ? { mode: mode() } : {}),
    });
  };

  return (
    <div class="modal-bg" onPointerDown={(e) => e.target === e.currentTarget && p.onCancel()}>
      <form class="modal" onSubmit={submit}>
        <h2>Novo agente</h2>
        <label>Tipo</label>
        <div class="orq-seg">
          <For each={p.kinds}>
            {(k) => (
              <button type="button" classList={{ on: kind() === k }} onClick={() => setKind(k as CardKind)}>
                {KIND_NAME[k as CardKind] ?? k}
              </button>
            )}
          </For>
        </div>
        <label>Papel</label>
        <div class="orq-seg">
          <button type="button" classList={{ on: role() === "maestro" }} onClick={() => choose("maestro")}>♛ Maestro</button>
          <button type="button" classList={{ on: role() === "trabalhador" }} onClick={() => choose("trabalhador")}>Trabalhador</button>
        </div>
        <Show when={kind() === "claude"}>
          <div class="model-row">
            <div>
              <label>Modelo</label>
              <select value={model()} onChange={(e) => setModel(e.currentTarget.value)}>
                <For each={MODELS}>{(m) => <option value={m}>{m || "padrão"}</option>}</For>
              </select>
            </div>
            <div>
              <label>Esforço</label>
              <select value={effort()} onChange={(e) => setEffort(e.currentTarget.value)}>
                <For each={EFFORTS}>{(m) => <option value={m}>{m || "padrão"}</option>}</For>
              </select>
            </div>
          </div>
          <label>Permissões</label>
          <div class="orq-seg">
            <For each={MODES}>
              {(m) => (
                <button type="button" title={m.dica} classList={{ on: mode() === m.key }} onClick={() => setMode(m.key)}>
                  {m.nome}
                </button>
              )}
            </For>
          </div>
        </Show>
        <label>Nome</label>
        <input value={name()} onInput={(e) => setName(e.currentTarget.value)} placeholder={role() === "maestro" ? "Maestro" : "ex.: Revisor, Testes, Front…"} />
        <label>Pasta do projeto</label>
        <input value={cwd()} onInput={(e) => setCwd(e.currentTarget.value)} placeholder="C:\Users\...\meu-projeto  (vazio = pasta do usuário)" />
        <div class="recent">
          <For each={recent}>{(r) => <button type="button" class="chip" onClick={() => setCwd(r)}>{r.split(/[\\/]/).pop()}</button>}</For>
        </div>
        <p class="dim hint">
          {kind() === "claude"
            ? MODES.find((m) => m.key === mode())!.dica
            : "Terminal comum: você digita e vê tudo aqui no cartão."}
        </p>
        <div class="modal-actions">
          <button type="button" class="btn" onClick={() => p.onCancel()}>Cancelar</button>
          <button type="submit" class="btn primary">Criar</button>
        </div>
      </form>
    </div>
  );
}
