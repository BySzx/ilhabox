import { ExternalLink, Play, Ticket } from "lucide-solid";
import { createMemo, createSignal, For, Show, type JSX } from "solid-js";
import { cmd } from "../../lib/api";
import { DAY, dur, entries, isPaused, isRunning, isTicket, now, openTicket, startOfDay, type Entry } from "../../lib/state";
import { feedback, note } from "../ui";
import { resume } from "./Horas";

type Row = { numero: string; assunto: string; hoje: number; total: number; dias: number; ultimo: number; vivo: boolean; pausado?: Entry; aLancar: number };

/** Tickets worked on, from the hours themselves (each one once, newest first). */
function rows(since: number, at: number): Row[] {
  const map = new Map<string, Row>();
  const today = startOfDay(at);
  for (const e of entries()) {
    if (!isTicket(e) || !e.ticket) continue;
    const segs = e.segs.filter((g) => (g.e ?? at) >= since);
    if (!segs.length) continue;
    const r = map.get(e.ticket) ?? { numero: e.ticket, assunto: "", hoje: 0, total: 0, dias: 0, ultimo: 0, vivo: false, aLancar: 0 };
    r.assunto ||= e.desc;
    for (const g of segs) {
      const t = (g.e ?? at) - g.s;
      r.total += t;
      if (g.s >= today) r.hoje += t;
      if (g.e != null && !g.sent) r.aLancar += 1;
      r.ultimo = Math.max(r.ultimo, g.e ?? at);
    }
    r.dias = new Set(e.segs.map((g) => startOfDay(g.s))).size;
    r.vivo ||= isRunning(e);
    if (isPaused(e) && !e.done) r.pausado = e;
    map.set(e.ticket, r);
  }
  return [...map.values()].sort((a, b) => Number(b.vivo) - Number(a.vivo) || b.ultimo - a.ultimo);
}

const open = (n: string) => void cmd("abrir_ticket", { numero: n }).then(() => note(`Abrindo #${n} no PC`), feedback);

export function Tickets(): JSX.Element {
  const [range, setRange] = createSignal<"hoje" | "semana">("hoje");
  const list = createMemo(() => rows(range() === "hoje" ? startOfDay(now()) : startOfDay(now()) - 6 * DAY, now()));
  const fresh = () => {
    const t = openTicket();
    return t && now() - t.em < 2 * 3_600_000 ? t : null;
  };
  const known = (n: string) => entries().filter((e) => e.ticket === n).at(-1);
  const startOrResume = (n: string, assunto: string) => {
    const e = known(n);
    if (e) return resume(e);
    void cmd("work_start", { tipo: "Ticket", ticket: n, desc: assunto }).then(() => note(`Apontando #${n}`), feedback);
  };

  return (
    <div class="tickets">
      <div class="tk-head">
        <b>Tickets</b>
        <span class="dim">tirados das suas horas</span>
        <span class="grow" />
        <div class="seg">
          <button classList={{ on: range() === "hoje" }} onClick={() => setRange("hoje")}>Hoje</button>
          <button classList={{ on: range() === "semana" }} onClick={() => setRange("semana")}>7 dias</button>
        </div>
      </div>

      <Show when={fresh()}>
        {(t) => (
          <div class="card tk-open">
            <Ticket size={20} />
            <div class="tk-text">
              <span class="label">Aberto agora no Movidesk</span>
              <b>
                <span class="mono">#{t().numero}</span> {t().assunto}
              </b>
            </div>
            <Show when={!known(t().numero) || !isRunning(known(t().numero)!)}>
              <button class="btn green" onClick={() => startOrResume(t().numero, t().assunto)}>
                <Play size={15} /> {known(t().numero) ? "Continuar" : "Apontar"}
              </button>
            </Show>
          </div>
        )}
      </Show>

      <div class="tk-list">
        <For each={list()} fallback={<div class="empty dim">Nenhum ticket apontado {range() === "hoje" ? "hoje" : "nos últimos 7 dias"}</div>}>
          {(r) => (
            <div class="card tk-row" classList={{ live: r.vivo }}>
              <span class="mono tk-num">#{r.numero}</span>
              <div class="tk-text">
                <b>{r.assunto || "Sem assunto"}</b>
                <span class="dim small">
                  {r.vivo ? "em andamento" : r.pausado ? "pausado" : "concluído"}
                  {range() === "semana" && r.dias > 1 ? ` · ${r.dias} dias` : ""}
                  {r.aLancar ? ` · ${r.aLancar} ${r.aLancar === 1 ? "período" : "períodos"} a lançar` : ""}
                </span>
              </div>
              <span class="mono tk-time">{dur(range() === "hoje" ? r.hoje : r.total)}</span>
              <Show when={r.pausado}>
                {(e) => (
                  <button class="icon-btn" onClick={() => resume(e())} aria-label="Continuar">
                    <Play size={16} />
                  </button>
                )}
              </Show>
              <button class="icon-btn" onClick={() => open(r.numero)} aria-label="Abrir no Movidesk">
                <ExternalLink size={16} />
              </button>
            </div>
          )}
        </For>
      </div>
      <Show when={list().length}>
        <span class="dim small tk-foot">
          {list().length} {list().length === 1 ? "ticket" : "tickets"} · {dur(list().reduce((s, r) => s + (range() === "hoje" ? r.hoje : r.total), 0))} no total
        </span>
      </Show>
    </div>
  );
}

