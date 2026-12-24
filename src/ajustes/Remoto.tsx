import qrcode from "qrcode-generator";
import { Smartphone, Trash2 } from "lucide-solid";
import { createSignal, For, onCleanup, onMount, Show, type JSX } from "solid-js";
import { cmd, on } from "../lib/api";

type Status = {
  ligado: boolean;
  porta: number;
  pc: string;
  tailscale: { instalado?: boolean; estado?: string; ip?: string; nome?: string } | null;
  ouvindo: string | null;
  erro: string;
  codigo: { codigo: string; restaS: number } | null;
  aparelhos: { id: string; nome: string; criado: number; visto: number }[];
  apk: string;
};

const quando = (t: number) => new Date(t).toLocaleString("pt-BR", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

function Qr(props: { texto: string }): JSX.Element {
  const q = qrcode(0, "M");
  q.addData(props.texto);
  q.make();
  return <div class="qr" innerHTML={q.createSvgTag({ cellSize: 4, margin: 2, scalable: true })} />;
}

/** Settings: the Orquestra on the user's own phone, over Tailscale. */
export function Remoto(): JSX.Element {
  const [st, setSt] = createSignal<Status | null>(null);
  const [msg, setMsg] = createSignal("");
  const [resta, setResta] = createSignal(0);

  const aplicar = (s: Status | null | undefined) => {
    if (!s) return;
    setSt(s);
    setResta(s.codigo?.restaS ?? 0);
  };
  const fazer = (nome: string, args: Record<string, unknown> = {}) =>
    void cmd<Status>(nome, args).then(
      (s) => {
        aplicar(s);
        setMsg("");
      },
      (e: Error) => setMsg(e.message),
    );

  onMount(() => {
    on<Status>("remoto", aplicar);
    void cmd<Status>("remoto").then(aplicar, () => undefined);
    const t = window.setInterval(() => setResta((r) => Math.max(0, r - 1)), 1000);
    onCleanup(() => window.clearInterval(t));
  });

  const endereco = () => st()?.tailscale?.ip || st()?.ouvindo?.split(":")[0] || "";

  return (
    <section class="box wide">
      <h2>
        <Smartphone size={16} /> Orquestra no seu celular (de qualquer lugar)
      </h2>
      <span class="hint">
        Acompanhe os agentes, receba aviso quando um terminar ou precisar de você, aprove pedidos, mande tarefas pro Maestro e veja os terminais ao vivo pelo app Orquestra
        Remoto. A conexão passa pelo Tailscale (uma VPN só sua, criptografada): só aparelhos da sua conta chegam aqui, e cada celular precisa ser pareado com um código.
      </span>
      <Show
        when={st()?.ligado}
        fallback={
          <div class="row">
            <button class="btn" onClick={() => fazer("remoto_ligar")}>
              Ligar o controle pelo celular
            </button>
            <span class="hint">{msg()}</span>
          </div>
        }
      >
        <div class="status" classList={{ ok: !!st()?.ouvindo, bad: !st()?.ouvindo }}>
          <Show when={st()?.ouvindo} fallback={<span>{st()?.erro || "Procurando o Tailscale…"}</span>}>
            <span>
              Pronto em <b class="mono">{st()!.ouvindo}</b>
              <Show when={st()?.tailscale?.nome}>
                <span class="dim"> · {st()!.tailscale!.nome}</span>
              </Show>
            </span>
          </Show>
        </div>
        <ol class="passos hint">
          <li>
            Instale o Tailscale neste PC e no celular (<span class="mono">tailscale.com/download</span>) e entre na mesma conta nos dois.
          </li>
          <li>Na primeira vez, o Windows pergunta se libera a IlhaBox na rede: permita (pode pedir senha de administrador).</li>
          <li>Instale no celular o app Orquestra Remoto: aponte a câmera para o código ao lado.</li>
          <li>
            Toque em <b>Gerar código</b> aqui e, no app, em <b>Adicionar PC</b>: digite o endereço <b class="mono">{endereco() || "deste PC no Tailscale"}</b> e o código.
          </li>
        </ol>
        <div class="row remoto-pareio">
          <div class="qr-link" title={st()!.apk}>
            <Qr texto={st()!.apk} />
            <span class="hint">App Orquestra Remoto</span>
          </div>
          <div class="pareio">
            <Show
              when={st()?.codigo && resta() > 0}
              fallback={
                <button class="btn" disabled={!st()?.ouvindo} onClick={() => fazer("remoto_codigo")}>
                  Gerar código
                </button>
              }
            >
              <span class="codigo mono">{st()!.codigo!.codigo.replace(/(\d{3})(\d{3})/, "$1 $2")}</span>
              <span class="hint">
                Endereço <b class="mono">{endereco()}</b> · vale por {Math.floor(resta() / 60)}:{String(resta() % 60).padStart(2, "0")} · uma vez só
              </span>
            </Show>
          </div>
        </div>
        <Show when={st()?.aparelhos.length}>
          <div class="aparelhos">
            <For each={st()!.aparelhos}>
              {(a) => (
                <div class="aparelho">
                  <Smartphone size={15} />
                  <b>{a.nome}</b>
                  <span class="hint">
                    pareado em {quando(a.criado)} · visto {quando(a.visto)}
                  </span>
                  <span class="grow" />
                  <button class="icon danger" title="Remover este celular" onClick={() => fazer("remoto_remover", { id: a.id })}>
                    <Trash2 size={15} />
                  </button>
                </div>
              )}
            </For>
          </div>
        </Show>
        <div class="row">
          <button class="btn ghost" onClick={() => fazer("remoto_desligar")}>
            Desligar
          </button>
          <span class="hint">{msg()}</span>
        </div>
      </Show>
    </section>
  );
}
