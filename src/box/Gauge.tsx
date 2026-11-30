import { type JSX } from "solid-js";

/** Small line graph of the last minute; `max` fixes the scale (100 for %), else it follows the data. */
export function Spark(p: { data: number[]; color: string; max?: number; height?: number }): JSX.Element {
  const w = 120;
  const h = () => p.height ?? 34;
  const path = () => {
    const d = p.data.length ? p.data : [0];
    const top = p.max ?? Math.max(1, ...d) * 1.15;
    const step = w / Math.max(1, d.length - 1);
    return d.map((v, i) => `${(i * step).toFixed(1)},${(h() - (Math.min(v, top) / top) * (h() - 2) - 1).toFixed(1)}`).join(" ");
  };
  const id = `g${Math.random().toString(36).slice(2, 8)}`;
  return (
    <svg class="spark" viewBox={`0 0 ${w} ${h()}`} preserveAspectRatio="none" style={{ height: `${h()}px` }}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stop-color={p.color} stop-opacity="0.35" />
          <stop offset="1" stop-color={p.color} stop-opacity="0" />
        </linearGradient>
      </defs>
      <polygon points={`0,${h()} ${path()} ${w},${h()}`} fill={`url(#${id})`} />
      <polyline points={path()} fill="none" stroke={p.color} stroke-width="1.6" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
    </svg>
  );
}

/** Round gauge 0–100 with the value in the middle. */
export function Ring(p: { value: number | null | undefined; color: string; size?: number; label?: string; sub?: string; text?: string }): JSX.Element {
  const size = () => p.size ?? 92;
  const r = () => size() / 2 - 7;
  const c = () => 2 * Math.PI * r();
  const v = () => Math.max(0, Math.min(100, p.value ?? 0));
  return (
    <div class="ring" style={{ width: `${size()}px` }}>
      <svg width={size()} height={size()} viewBox={`0 0 ${size()} ${size()}`}>
        <circle cx={size() / 2} cy={size() / 2} r={r()} fill="none" stroke="rgba(255,255,255,0.08)" stroke-width="7" />
        <circle
          cx={size() / 2}
          cy={size() / 2}
          r={r()}
          fill="none"
          stroke={p.color}
          stroke-width="7"
          stroke-linecap="round"
          stroke-dasharray={`${(c() * v()) / 100} ${c()}`}
          transform={`rotate(-90 ${size() / 2} ${size() / 2})`}
          style={{ transition: "stroke-dasharray 0.6s ease" }}
        />
      </svg>
      <div class="ring-mid" style={{ height: `${size()}px` }}>
        <b class="mono">{p.text ?? (p.value == null ? "–" : `${Math.round(v())}%`)}</b>
      </div>
      {p.label && <span class="ring-label">{p.label}</span>}
      {p.sub && <span class="ring-sub dim">{p.sub}</span>}
    </div>
  );
}

export const COLORS = { cpu: "#2dd4bf", gpu: "#a3e635", ram: "#a78bfa", rede: "#fb923c", disco: "#60a5fa", bat: "#34d399" };

export function bytesRate(b: number): string {
  if (b >= 1_048_576) return `${(b / 1_048_576).toFixed(1)} MB/s`;
  if (b >= 1024) return `${Math.round(b / 1024)} KB/s`;
  return `${Math.round(b)} B/s`;
}

export const gb = (mb: number | null | undefined) => (mb == null ? "–" : mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${Math.round(mb)} MB`);
