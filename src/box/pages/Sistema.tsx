import { ArrowDown, ArrowUp } from "lucide-solid";
import { For, Show, type JSX } from "solid-js";
import { hist, sys } from "../../lib/state";
import { bytesRate, COLORS, gb, Spark } from "../Gauge";

const pct = (a: number, b: number) => (b ? Math.round((a / b) * 100) : 0);

function upFor(s: number | null | undefined): string {
  if (s == null) return "";
  const h = Math.floor(s / 3600);
  const d = Math.floor(h / 24);
  return d ? `ligado há ${d} d ${h % 24} h` : `ligado há ${h} h ${Math.floor((s % 3600) / 60)} min`;
}

function Bar(p: { label: string; used: number; total: number; color: string; text?: string }): JSX.Element {
  return (
    <div class="sbar">
      <div class="sbar-top">
        <span>{p.label}</span>
        <span class="mono dim">{p.text ?? `${gb(p.used)} / ${gb(p.total)}`}</span>
      </div>
      <div class="meter">
        <i style={{ width: `${pct(p.used, p.total)}%`, background: p.color }} />
      </div>
    </div>
  );
}

export function Sistema(): JSX.Element {
  const s = () => sys();
  return (
    <div class="sistema">
      <div class="card sys-card">
        <div class="sys-head">
          <span class="m-label" style={{ color: COLORS.cpu }}>Processador</span>
          <span class="dim small ellipsis">{s()?.cpu.nome}</span>
        </div>
        <b class="sys-big mono">{s()?.cpu.uso ?? "–"}<small>%</small></b>
        <span class="dim small">{s()?.cpu.nucleos} núcleos</span>
        <Spark data={hist().cpu} color={COLORS.cpu} max={100} height={58} />
      </div>

      <div class="card sys-card">
        <div class="sys-head">
          <span class="m-label" style={{ color: COLORS.gpu }}>Placa de vídeo</span>
          <span class="dim small ellipsis">{s()?.gpu?.nome ?? "não identificada"}</span>
        </div>
        <b class="sys-big mono">{s()?.gpu?.uso ?? "–"}<small>%</small></b>
        <Show when={s()?.gpu?.vram_total}>
          <span class="dim small mono">memória de vídeo {gb(s()!.gpu!.vram_usada)} / {gb(s()!.gpu!.vram_total)}</span>
        </Show>
        <Spark data={hist().gpu} color={COLORS.gpu} max={100} height={58} />
      </div>

      <div class="card sys-card">
        <div class="sys-head">
          <span class="m-label" style={{ color: COLORS.ram }}>Memória e discos</span>
          <span class="dim small">{upFor(s()?.ligado_ha)}</span>
        </div>
        <Show when={s()}>
          {(v) => <Bar label="RAM" used={v().ram.usada} total={v().ram.total} color={COLORS.ram} />}
        </Show>
        <Show when={s()?.gpu?.vram_total}>
          <Bar label="Memória de vídeo" used={s()!.gpu!.vram_usada ?? 0} total={s()!.gpu!.vram_total!} color={COLORS.gpu} />
        </Show>
        <For each={s()?.discos ?? []}>
          {(d) => <Bar label={`Disco ${d.nome}`} used={d.usado} total={d.total} color={COLORS.disco} text={`${pct(d.usado, d.total)}% · livre ${gb(d.total - d.usado)}`} />}
        </For>
      </div>

      <div class="card sys-card">
        <div class="sys-head">
          <span class="m-label" style={{ color: COLORS.rede }}>Rede</span>
          <span class="dim small mono">{s()?.rede.ping != null ? `ping ${s()!.rede.ping} ms` : "sem ping"}</span>
        </div>
        <div class="net-rates">
          <span>
            <ArrowDown size={15} /> <b class="mono">{bytesRate(s()?.rede.desce ?? 0)}</b>
          </span>
          <span class="dim">
            <ArrowUp size={15} /> <b class="mono">{bytesRate(s()?.rede.sobe ?? 0)}</b>
          </span>
        </div>
        <Spark data={hist().rede} color={COLORS.rede} height={70} />
      </div>
    </div>
  );
}
