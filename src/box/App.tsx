import { Activity, Bot, CloudSun, Clock3, Cpu, Download, House, LayoutGrid, MessageCircle, Music, Ticket, Zap } from "lucide-solid";
import { createEffect, createSignal, For, on, onMount, Show, type JSX } from "solid-js";
import { cmd, online, phone, onPc } from "../lib/api";
import { rgba } from "../lib/color";
import { agenteAviso, agentes, artColor, clock, setAgenteAviso, config, isLunch, length, media, now, onNewMessage, openTicket, paused, running, sys, tag, toast, update } from "../lib/state";
import { Agentes } from "./pages/Agentes";
import { Ambiente } from "./pages/Ambiente";
import { Atalhos } from "./pages/Atalhos";
import { Automacao } from "./pages/Automacao";
import { Horas } from "./pages/Horas";
import { Inicio } from "./pages/Inicio";
import { Musica } from "./pages/Musica";
import { Sistema } from "./pages/Sistema";
import { Status } from "./pages/Status";
import { Tickets } from "./pages/Tickets";
import { Whats } from "./pages/Whats";
import { Pointer } from "./Pointer";
import { idleFor, markActive, RULES, setSwitching, switching, type RuleId } from "./rules";
import { Resting, SuggestionCard } from "./Suggest";
import { feedback, note, Notes } from "./ui";
import { initials, tint } from "./whatsUi";

const PAGES: { id: string; label: string; icon: (p: { size: number }) => JSX.Element; view: () => JSX.Element }[] = [
  { id: "inicio", label: "Início", icon: House, view: Inicio },
  { id: "horas", label: "Horas", icon: Clock3, view: Horas },
  { id: "tickets", label: "Tickets", icon: Ticket, view: Tickets },
  { id: "musica", label: "Música", icon: Music, view: Musica },
  { id: "whats", label: "Whats", icon: MessageCircle, view: Whats },
  { id: "atalhos", label: "Atalhos", icon: LayoutGrid, view: Atalhos },
  { id: "agentes", label: "Agentes", icon: Bot, view: Agentes },
  { id: "status", label: "Status", icon: Activity, view: Status },
  { id: "sistema", label: "Sistema", icon: Cpu, view: Sistema },
  { id: "ambiente", label: "Ambiente", icon: CloudSun, view: Ambiente },
  { id: "automacao", label: "Automação", icon: Zap, view: Automacao },
];
export const PAGE_IDS = PAGES.map((p) => p.id);

export const [page, setPage] = createSignal(0);
let track!: HTMLDivElement;
let dock!: HTMLElement;

export function go(id: string): void {
  const i = PAGES.findIndex((p) => p.id === id);
  if (i >= 0) track.scrollTo({ left: i * track.clientWidth, behavior: "smooth" });
}

let switchT = 0;
/** An automatic page change: announced for 4 s (Ficar cancels), only when nobody is using the panel. */
function trigger(id: RuleId): void {
  const rule = RULES.find((r) => r.id === id);
  if (!rule || !config.regras.includes(id) || config.regrasPausaAte > Date.now() || idleFor() < 15_000) return;
  if (PAGE_IDS[page()] === rule.page || switching()) return;
  setSwitching({ label: rule.label, page: rule.page, until: Date.now() + 4000 });
  clearTimeout(switchT);
  switchT = window.setTimeout(() => {
    const s = switching();
    setSwitching(null);
    if (s) go(s.page);
  }, 4000);
}

function watchRules(): void {
  createEffect(on(() => media.active && media.playing, (now, before) => now && before === false && trigger("musica")));
  onNewMessage((m) => m.id >= 0 && trigger("whats"));
  createEffect(on(() => sys()?.microfone ?? null, (now, before) => now && !before && trigger("reuniao")));
  createEffect(on(() => openTicket()?.numero, (n, before) => n && before !== undefined && n !== before && trigger("ticket"), { defer: true }));
  let lastEvening = "";
  setInterval(() => {
    const d = new Date();
    const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
    if (hm === config.fimTurno && lastEvening !== d.toDateString()) {
      lastEvening = d.toDateString();
      trigger("noite");
    }
  }, 20_000);
}

export function App(): JSX.Element {
  onMount(() => {
    // The page in view follows the swipe; the dock follows the page.
    track.addEventListener("scroll", () => setPage(Math.round(track.scrollLeft / Math.max(1, track.clientWidth))), { passive: true });
    window.addEventListener("resize", () => track.scrollTo({ left: page() * track.clientWidth }));
    onNewMessage(() => phone?.vibrate(60));
    window.addEventListener("pointerdown", markActive, { passive: true });
    watchRules();
  });
  // Ten pages don't fit the rail: it scrolls, and keeps the page in view visible.
  createEffect(on(page, (i) => (dock?.children[i] as HTMLElement | undefined)?.scrollIntoView({ block: "nearest", behavior: "smooth" })));
  const time = () => new Date(now()).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });

  return (
    <div class="app" style={{ "--tint": rgba(artColor(), 0.16) }}>
      <header class="bar">
        <div class="brand">
          <span class="dot" classList={{ off: !online() }} />
          IlhaBox
        </div>
        <Show
          when={running()}
          fallback={
            <Show when={paused()[0]}>
              {(p) => (
                <button class="pill amber" onClick={() => go("horas")}>
                  <span class="bars" />
                  <span>Pausado</span>
                  <span class="dim">{tag(p())}</span>
                </button>
              )}
            </Show>
          }
        >
          {(r) => (
            <button class="pill" classList={{ lunchpill: isLunch(r()) }} onClick={() => go("horas")}>
              <span class="rec" />
              <span class="mono">{clock(length(r(), now()))}</span>
              <span class="dim">{tag(r())}</span>
            </button>
          )}
        </Show>
        <div class="bar-end" classList={{ alone: !running() && !paused()[0] }}>
          <Show when={update().version}>
            <button class="chip green" onClick={() => void cmd("update_install").then(() => note("Atualizando o PC…"), feedback)}>
              <Download size={14} />
              {update().progress != null ? `${Math.round((update().progress ?? 0) * 100)}%` : `Atualizar ${update().version}`}
            </button>
          </Show>
          <Show when={config.canal === "teste"}>
            <span class="chip test">teste v{update().current}</span>
          </Show>
          <span class="mono time">{time()}</span>
        </div>
      </header>

      <nav class="dock" ref={dock}>
        <For each={PAGES}>
          {(p, i) => (
            <button classList={{ on: page() === i() }} onClick={() => go(p.id)} aria-label={p.label}>
              <p.icon size={22} />
              <span>{p.label}</span>
              <Show when={p.id === "agentes" && agentes().lista.some((a) => a.fase === "esperando")}>
                <i class="dock-badge" />
              </Show>
            </button>
          )}
        </For>
      </nav>

      <main class="track" ref={track}>
        <For each={PAGES}>{(p) => <section class="page">{p.view()}</section>}</For>
      </main>

      <Show when={toast()}>
        {(m) => (
          <button class="wtoast" onClick={() => void cmd("whats_abrir").catch(feedback)}>
            <span class="avatar" style={{ background: tint(m().chat) }}>
              <Show when={m().avatar} fallback={initials(m().chat)}>
                <img src={m().avatar!} alt="" />
              </Show>
            </span>
            <span class="wt-body">
              <b>{m().chat}</b>
              <span>{m().text}</span>
            </span>
          </button>
        )}
      </Show>

      <Show when={agenteAviso()}>
        {(a) => (
          <button
            class="wtoast agtoast"
            classList={{ wait: a().tipo === "esperando" }}
            onClick={() => {
              setAgenteAviso(null);
              go("agentes");
            }}
          >
            <span class="ag-ico">
              <Bot size={22} />
            </span>
            <span class="wt-body">
              <b>
                {a().quem} · {a().tipo === "esperando" ? "precisa de você" : "terminou"}
              </b>
              <span>{a().texto}</span>
            </span>
          </button>
        )}
      </Show>

      <Show when={switching()}>
        {(s) => (
          <div class="switch-toast">
            <span class="sw-count mono">{Math.max(1, Math.ceil((s().until - now()) / 1000))}</span>
            <span class="sw-text">
              <b>{s().label}</b>
              <span class="dim">indo para {PAGES.find((p) => p.id === s().page)?.label}</span>
            </span>
            <button class="btn ghost sm" onClick={() => setSwitching(null)}>
              Ficar
            </button>
            <button
              class="btn sm"
              onClick={() => {
                const p = s().page;
                setSwitching(null);
                go(p);
              }}
            >
              Ir agora
            </button>
          </div>
        )}
      </Show>

      <SuggestionCard />
      <Notes />
      <Resting />
      <Show when={!onPc}>
        <Pointer />
      </Show>

      <Show when={!online()}>
        <div class="offline">
          <div class="spinner" />
          <b>Procurando o PC…</b>
          <span class="dim">Deixe o cabo USB conectado e a IlhaBox aberta no computador.</span>
          <Show when={phone}>
            <button class="btn" onClick={() => phone?.home()}>Usar o celular</button>
          </Show>
        </div>
      </Show>
    </div>
  );
}
