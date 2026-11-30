import { BatteryCharging, BatteryMedium, Bell, Thermometer } from "lucide-solid";
import { createMemo, For, Show, type JSX } from "solid-js";
import { clima, config, hhmm, msgs, now, openTicket, phoneBattery, ponto, saveConfig, sys } from "../../lib/state";
import { RULES } from "../rules";
import { feedback } from "../ui";
import { ago } from "../whatsUi";

const toggle = (id: string) => {
  const on = config.regras.includes(id);
  void saveConfig({ regras: on ? config.regras.filter((r) => r !== id) : [...config.regras, id] }).catch(feedback);
};

export function Automacao(): JSX.Element {
  const pausedUntil = () => (config.regrasPausaAte > now() ? config.regrasPausaAte : 0);
  const mic = () => sys()?.microfone ?? null;
  const bat = () => phoneBattery();

  /** The latest things that happened, newest first. */
  const events = createMemo(() => {
    const list: { at: number; title: string; text: string }[] = msgs()
      .slice(-4)
      .map((m) => ({ at: m.at, title: m.chat, text: m.text }));
    const t = openTicket();
    if (t) list.push({ at: t.em, title: `Ticket #${t.numero}`, text: t.assunto || "aberto no Movidesk" });
    const p = ponto()?.ultimo;
    if (p) list.push({ at: p.em, title: "Ponto", text: p.msg });
    return list.sort((a, b) => b.at - a.at).slice(0, 5);
  });

  return (
    <div class="automacao">
      <div class="card rules-card">
        <div class="rules-head">
          <span class="label">Trocar de tela sozinho</span>
          <button class="btn ghost sm" onClick={() => void saveConfig({ regrasPausaAte: pausedUntil() ? 0 : Date.now() + 3_600_000 }).catch(feedback)}>
            {pausedUntil() ? "Retomar" : "Pausar 1 h"}
          </button>
        </div>
        <Show when={pausedUntil()}>
          <span class="dim small">pausado até {hhmm(pausedUntil())}</span>
        </Show>
        <For each={RULES}>
          {(r) => (
            <button class="rule" classList={{ on: config.regras.includes(r.id), paused: !!pausedUntil() }} onClick={() => toggle(r.id)}>
              <span class="ellipsis">{r.label}</span>
              <i class="switch" />
            </button>
          )}
        </For>
        <span class="dim small">Só troca quando o painel está parado há 15 s, e avisa antes.</span>
      </div>

      <div class="card onair-card" classList={{ live: !!mic() }}>
        <div class="onair">NO AR</div>
        <span class="dim small">{mic() ? `${mic()} está usando o microfone` : "nenhuma chamada agora"}</span>
      </div>

      <div class="card temp-card">
        <span class="label">
          <Thermometer size={12} /> Temperatura
        </span>
        <div class="temps">
          <span>
            <b class="mono">{clima()?.temp != null ? `${Math.round(clima()!.temp!)}°` : "–"}</b>
            <span class="dim small">lá fora</span>
          </span>
          <span>
            <b class="mono">{bat()?.temp != null ? `${Math.round(bat()!.temp!)}°` : "–"}</b>
            <span class="dim small">celular</span>
          </span>
        </div>
      </div>

      <div class="card bat-card">
        <span class="label">Baterias</span>
        <div class="bat-row">
          <Show when={bat()?.carregando} fallback={<BatteryMedium size={18} />}>
            <BatteryCharging size={18} />
          </Show>
          <span>Celular</span>
          <div class="meter">
            <i style={{ width: `${bat()?.nivel ?? 0}%`, background: (bat()?.nivel ?? 100) <= 20 ? "#f87171" : "#34d399" }} />
          </div>
          <b class="mono">{bat()?.nivel != null ? `${bat()!.nivel}%` : "–"}</b>
        </div>
      </div>

      <div class="card notif-card">
        <span class="label">
          <Bell size={12} /> Últimos avisos
        </span>
        <For each={events()} fallback={<span class="dim small">nada por enquanto</span>}>
          {(e) => (
            <div class="notif">
              <b class="ellipsis">{e.title}</b>
              <span class="dim small mono">{ago(e.at, now())}</span>
              <span class="dim small notif-text">{e.text}</span>
            </div>
          )}
        </For>
      </div>
    </div>
  );
}
