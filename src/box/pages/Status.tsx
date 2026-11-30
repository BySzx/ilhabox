import { Minus, Plus, Volume2, VolumeX } from "lucide-solid";
import { createMemo, For, Show, type JSX } from "solid-js";
import { cmd } from "../../lib/api";
import { byKind, config, dur, entriesOf, now, phoneBattery, startOfDay, sys, worked } from "../../lib/state";
import { COLORS, gb, Ring } from "../Gauge";
import { feedback } from "../ui";

const setVolume = (args: { nivel?: number; mudo?: boolean }) => void cmd("volume", args).catch(feedback);

export function Status(): JSX.Element {
  const today = createMemo(() => entriesOf(startOfDay(now())));
  const total = () => worked(today(), now());
  const goal = () => Math.max(1, config.metaMin) * 60000;
  const kinds = createMemo(() => byKind(today(), now()).slice(0, 5));
  const s = () => sys();
  const vol = () => s()?.volume;
  const bat = () => phoneBattery();
  const top = () => (s()?.top ?? []).slice(0, 5);

  return (
    <div class="status-page">
      <div class="rings">
        <div class="card ring-card">
          <Ring value={s()?.cpu.uso} color={COLORS.cpu} label="CPU" sub={`${s()?.cpu.nucleos ?? "–"} núcleos`} />
        </div>
        <div class="card ring-card">
          <Ring value={s() ? (s()!.ram.usada / s()!.ram.total) * 100 : null} color={COLORS.ram} label="RAM" sub={`${gb(s()?.ram.usada)} / ${gb(s()?.ram.total)}`} />
        </div>
        <div class="card ring-card">
          <Ring value={bat()?.nivel} color={(bat()?.nivel ?? 100) <= 20 ? "#f87171" : COLORS.bat} label="Celular" sub={bat() ? `${bat()!.carregando ? "carregando" : "na bateria"}${bat()!.temp != null ? ` · ${Math.round(bat()!.temp!)}°C` : ""}` : "sem leitura"} />
        </div>
        <div class="card ring-card">
          <Ring value={(total() / goal()) * 100} text={dur(total())} color="#fbbf24" label="Apontado" sub={`meta ${dur(goal())}`} />
        </div>
      </div>

      <div class="status-row">
        <div class="card top-cpu">
          <span class="label">Mais processador agora</span>
          <For each={top()} fallback={<span class="dim small">lendo…</span>}>
            {(p, i) => (
              <div class="top-row">
                <span class="top-ix" style={{ background: ["#7c3aed", "#2563eb", "#059669", "#d97706", "#db2777"][i() % 5] }}>{p.nome.slice(0, 1).toUpperCase()}</span>
                <span class="ellipsis">
                  {p.nome}
                  <Show when={p.n > 1}>
                    <span class="dim"> ×{p.n}</span>
                  </Show>
                </span>
                <span class="mono dim">{p.cpu.toFixed(1)}%</span>
              </div>
            )}
          </For>
        </div>

        <div class="card vol-card">
          <span class="label">Volume do PC</span>
          <b class="mono vol-big">{vol()?.mudo ? "mudo" : `${vol()?.nivel ?? "–"}%`}</b>
          <div
            class="vol-track"
            onClick={(e) => {
              const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
              setVolume({ nivel: Math.round(((r.bottom - e.clientY) / r.height) * 100), mudo: false });
            }}
          >
            <i style={{ height: `${vol()?.mudo ? 0 : (vol()?.nivel ?? 0)}%` }} />
          </div>
          <div class="vol-btns">
            <button class="icon-btn" onClick={() => setVolume({ nivel: Math.max(0, (vol()?.nivel ?? 0) - 10) })} aria-label="Diminuir">
              <Minus size={16} />
            </button>
            <button class="icon-btn" classList={{ on: !!vol()?.mudo }} onClick={() => setVolume({ mudo: !vol()?.mudo })} aria-label="Mudo">
              <Show when={vol()?.mudo} fallback={<Volume2 size={16} />}>
                <VolumeX size={16} />
              </Show>
            </button>
            <button class="icon-btn" onClick={() => setVolume({ nivel: Math.min(100, (vol()?.nivel ?? 0) + 10) })} aria-label="Aumentar">
              <Plus size={16} />
            </button>
          </div>
        </div>

        <div class="card kinds-card">
          <span class="label">Hoje por atividade</span>
          <For each={kinds()} fallback={<span class="dim small">nada apontado ainda</span>}>
            {([k, ms]) => (
              <div class="kind-row">
                <span class="ellipsis">{k}</span>
                <span class="mono">{dur(ms)}</span>
                <div class="meter">
                  <i style={{ width: `${Math.min(100, (ms / Math.max(1, total())) * 100)}%` }} />
                </div>
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
