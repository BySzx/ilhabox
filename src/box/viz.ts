export type Frame = {
  w: number;
  h: number;
  bands: number[];
  peaks: number[];
  wave: number[];
  bass: number;
  energy: number;
  beat: boolean;
  dt: number;
  hue: number;
  sat: number;
  img: HTMLImageElement | null;
};
type Draw = (ctx: CanvasRenderingContext2D, f: Frame) => void;

const C = (f: Frame, shift: number, l: number, a = 1) => `hsla(${(((f.hue + shift) % 360) + 360) % 360},${f.sat}%,${l}%,${a})`;
const mirror = (b: number[]) => [...b.slice().reverse(), ...b];

function curve(ctx: CanvasRenderingContext2D, pts: [number, number][]) {
  ctx.lineTo(pts[0][0], pts[0][1]);
  for (let i = 1; i < pts.length - 1; i++) ctx.quadraticCurveTo(pts[i][0], pts[i][1], (pts[i][0] + pts[i + 1][0]) / 2, (pts[i][1] + pts[i + 1][1]) / 2);
  const l = pts[pts.length - 1];
  ctx.lineTo(l[0], l[1]);
}

const barras = (): Draw => (ctx, f) => {
  const n = f.bands.length;
  const gap = 5;
  const bw = (f.w - gap * (n - 1)) / n;
  const g = ctx.createLinearGradient(0, f.h, 0, 0);
  g.addColorStop(0, C(f, 0, 50));
  g.addColorStop(1, C(f, 40, 88));
  for (let i = 0; i < n; i++) {
    const x = i * (bw + gap);
    const bh = Math.max(4, f.bands[i] * (f.h - 14));
    ctx.fillStyle = g;
    ctx.beginPath();
    ctx.roundRect(x, f.h - bh, bw, bh, Math.min(6, bw / 2));
    ctx.fill();
    ctx.fillStyle = "rgba(255,255,255,0.85)";
    ctx.fillRect(x, f.h - Math.max(4, f.peaks[i] * (f.h - 14)) - 7, bw, 3);
  }
};

const espelho = (): Draw => (ctx, f) => {
  const full = mirror(f.bands);
  const n = full.length;
  const gap = 3;
  const bw = (f.w - gap * (n - 1)) / n;
  const mid = f.h / 2;
  ctx.globalCompositeOperation = "lighter";
  for (let i = 0; i < n; i++) {
    const x = i * (bw + gap);
    const bh = 2 + full[i] * (mid - 8);
    const shift = (Math.abs(i - n / 2 + 0.5) / (n / 2)) * 90;
    ctx.fillStyle = C(f, shift, 60, 0.16);
    ctx.beginPath();
    ctx.roundRect(x - 2, mid - bh - 5, bw + 4, bh * 2 + 10, bw);
    ctx.fill();
    ctx.fillStyle = C(f, shift, 68, 0.95);
    ctx.beginPath();
    ctx.roundRect(x, mid - bh, bw, bh * 2, bw / 2);
    ctx.fill();
  }
  ctx.globalCompositeOperation = "source-over";
  ctx.fillStyle = "rgba(255,255,255,0.25)";
  ctx.fillRect(0, mid - 0.5, f.w, 1);
};

const anel = (): Draw => {
  let rot = 0;
  return (ctx, f) => {
    rot += f.dt * 0.00012 + f.bass * 0.006;
    const cx = f.w / 2;
    const cy = f.h / 2;
    const base = Math.min(f.w, f.h) * 0.22;
    const r = base * (1 + f.bass * 0.14);
    const full = [...f.bands, ...f.bands.slice().reverse()];
    const m = full.length;
    const room = Math.min(f.w, f.h) / 2 - r - 8;
    ctx.lineCap = "round";
    ctx.lineWidth = Math.max(2.5, ((2 * Math.PI * r) / m) * 0.55);
    ctx.globalCompositeOperation = "lighter";
    for (let k = 0; k < m; k++) {
      const a = rot + (k / m) * Math.PI * 2;
      const len = 3 + full[k] * room;
      const shift = Math.abs((k / m) * 2 - 1) * 110;
      const c = Math.cos(a);
      const s = Math.sin(a);
      ctx.strokeStyle = C(f, shift, 66, 0.95);
      ctx.beginPath();
      ctx.moveTo(cx + c * (r + 6), cy + s * (r + 6));
      ctx.lineTo(cx + c * (r + 6 + len), cy + s * (r + 6 + len));
      ctx.stroke();
    }
    const glow = ctx.createRadialGradient(cx, cy, r * 0.9, cx, cy, r * 1.6);
    glow.addColorStop(0, C(f, 0, 65, 0.35 + f.bass * 0.4));
    glow.addColorStop(1, C(f, 0, 65, 0));
    ctx.fillStyle = glow;
    ctx.fillRect(cx - r * 1.6, cy - r * 1.6, r * 3.2, r * 3.2);
    ctx.globalCompositeOperation = "source-over";
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.clip();
    if (f.img?.complete && f.img.naturalWidth) {
      ctx.translate(cx, cy);
      ctx.rotate(rot * 0.4);
      ctx.drawImage(f.img, -r, -r, r * 2, r * 2);
    } else {
      const g = ctx.createLinearGradient(cx - r, cy - r, cx + r, cy + r);
      g.addColorStop(0, C(f, 0, 55));
      g.addColorStop(1, C(f, 70, 35));
      ctx.fillStyle = g;
      ctx.fillRect(cx - r, cy - r, r * 2, r * 2);
    }
    ctx.restore();
    ctx.strokeStyle = "rgba(255,255,255,0.6)";
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(cx, cy, r, 0, Math.PI * 2);
    ctx.stroke();
  };
};

const ondas = (): Draw => {
  let phase = 0;
  return (ctx, f) => {
    phase += f.dt * 0.0022;
    const n = f.bands.length;
    ctx.globalCompositeOperation = "lighter";
    for (let L = 2; L >= 0; L--) {
      const pts: [number, number][] = [];
      for (let i = 0; i < n; i++) {
        const v = f.bands[i] * (1 - L * 0.18) + 0.035 * Math.sin(phase * (1 + L * 0.4) + i * 0.55 + L * 2);
        pts.push([(i / (n - 1)) * f.w, f.h - 6 - Math.max(0, v) * (f.h - 24)]);
      }
      const g = ctx.createLinearGradient(0, 0, 0, f.h);
      g.addColorStop(0, C(f, L * 40, 62, 0.6));
      g.addColorStop(1, C(f, L * 40, 45, 0.02));
      ctx.beginPath();
      ctx.moveTo(0, f.h);
      curve(ctx, pts);
      ctx.lineTo(f.w, f.h);
      ctx.closePath();
      ctx.fillStyle = g;
      ctx.fill();
      ctx.beginPath();
      ctx.moveTo(pts[0][0], pts[0][1]);
      curve(ctx, pts);
      ctx.strokeStyle = C(f, L * 40, 82, 0.9);
      ctx.lineWidth = 2;
      ctx.stroke();
    }
    ctx.globalCompositeOperation = "source-over";
  };
};

const osciloscopio = (): Draw => {
  const hist: number[][] = [];
  let gain = 1;
  return (ctx, f) => {
    const wv = f.wave.length ? f.wave : new Array(128).fill(0);
    const mx = wv.reduce((a, v) => Math.max(a, Math.abs(v)), 0);
    gain = Math.min(14, gain * 0.93 + (0.85 / Math.max(mx, 0.04)) * 0.07);
    hist.unshift(wv.map((v) => Math.max(-1, Math.min(1, v * gain))));
    if (hist.length > 7) hist.pop();
    const mid = f.h / 2;
    ctx.strokeStyle = "rgba(255,255,255,0.07)";
    ctx.lineWidth = 1;
    for (let k = 1; k < 8; k++) {
      ctx.beginPath();
      ctx.moveTo((k / 8) * f.w, 0);
      ctx.lineTo((k / 8) * f.w, f.h);
      ctx.stroke();
    }
    ctx.beginPath();
    ctx.moveTo(0, mid);
    ctx.lineTo(f.w, mid);
    ctx.stroke();
    const line = (w: number[]) => {
      ctx.beginPath();
      const pts = w.map((v, i) => [(i / (w.length - 1)) * f.w, mid - v * (mid - 12)] as [number, number]);
      ctx.moveTo(pts[0][0], pts[0][1]);
      curve(ctx, pts);
    };
    ctx.globalCompositeOperation = "lighter";
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    for (let j = hist.length - 1; j >= 1; j--) {
      line(hist[j]);
      ctx.strokeStyle = C(f, j * 12, 60, 0.22 * (1 - j / 7));
      ctx.lineWidth = 2;
      ctx.stroke();
    }
    line(hist[0]);
    for (const [w, a, l] of [[12, 0.1, 60], [6, 0.25, 65], [2.5, 1, 88]] as const) {
      ctx.strokeStyle = C(f, 0, l, a);
      ctx.lineWidth = w;
      ctx.stroke();
    }
    ctx.globalCompositeOperation = "source-over";
  };
};

type P = { x: number; y: number; vx: number; vy: number; life: number; max: number; size: number; hue: number };
const particulas = (): Draw => {
  const ps: P[] = [];
  let spin = 0;
  return (ctx, f) => {
    const cx = f.w / 2;
    const cy = f.h / 2;
    const k = f.dt / 16.7;
    spin += f.dt * 0.0004;
    const count = f.beat ? 46 : Math.round(f.energy * 5 * k);
    for (let c = 0; c < count; c++) {
      const a = Math.random() * Math.PI * 2 + spin;
      const sp = (0.8 + Math.random() * 3) * (f.beat ? 2.4 : 1) * (0.5 + f.bass);
      ps.push({ x: cx, y: cy, vx: Math.cos(a) * sp, vy: Math.sin(a) * sp, life: 0, max: 1100 + Math.random() * 1400, size: 1.2 + Math.random() * 2.6, hue: f.hue - 25 + Math.random() * 90 });
    }
    if (ps.length > 600) ps.splice(0, ps.length - 600);
    ctx.globalCompositeOperation = "lighter";
    for (let i = ps.length - 1; i >= 0; i--) {
      const p = ps[i];
      p.x += p.vx * k;
      p.y += p.vy * k;
      p.vx *= 0.99 ** k;
      p.vy *= 0.99 ** k;
      p.life += f.dt;
      if (p.life > p.max || p.x < -10 || p.x > f.w + 10 || p.y < -10 || p.y > f.h + 10) {
        ps.splice(i, 1);
        continue;
      }
      ctx.fillStyle = `hsla(${p.hue},${f.sat}%,68%,${1 - p.life / p.max})`;
      ctx.fillRect(p.x - p.size / 2, p.y - p.size / 2, p.size, p.size);
    }
    const r = Math.min(f.w, f.h) * (0.1 + f.bass * 0.16);
    const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, r * 2.2);
    g.addColorStop(0, "rgba(255,255,255,0.9)");
    g.addColorStop(0.25, C(f, 0, 65, 0.7));
    g.addColorStop(1, C(f, 0, 60, 0));
    ctx.fillStyle = g;
    ctx.fillRect(cx - r * 2.2, cy - r * 2.2, r * 4.4, r * 4.4);
    ctx.globalCompositeOperation = "source-over";
  };
};

const cascata = (): Draw => {
  let off: HTMLCanvasElement | null = null;
  return (ctx, f) => {
    const w = Math.round(f.w);
    const h = Math.round(f.h);
    if (!off || off.width !== w || off.height !== h) {
      off = document.createElement("canvas");
      off.width = w;
      off.height = h;
    }
    const o = off.getContext("2d");
    if (!o) return;
    const step = 3;
    o.globalCompositeOperation = "copy";
    o.drawImage(off, -step, 0);
    o.globalCompositeOperation = "source-over";
    const n = f.bands.length;
    const ch = h / n;
    for (let i = 0; i < n; i++) {
      const v = f.bands[i];
      if (v < 0.04) continue;
      o.fillStyle = `hsla(${f.hue - 50 + v * 110},${f.sat}%,${18 + v * 60}%,${Math.min(1, v * 1.4)})`;
      o.fillRect(w - step, h - (i + 1) * ch, step, ch + 0.5);
    }
    ctx.drawImage(off, 0, 0, f.w, f.h);
    const fade = ctx.createLinearGradient(0, 0, f.w * 0.25, 0);
    fade.addColorStop(0, "rgba(0,0,0,1)");
    fade.addColorStop(1, "rgba(0,0,0,0)");
    ctx.globalCompositeOperation = "destination-out";
    ctx.fillStyle = fade;
    ctx.fillRect(0, 0, f.w * 0.25, f.h);
    ctx.globalCompositeOperation = "source-over";
  };
};

const leds = (): Draw => (ctx, f) => {
  const n = f.bands.length;
  const rows = 14;
  const gap = 4;
  const bw = (f.w - gap * (n - 1)) / n;
  const bh = (f.h - gap * (rows - 1)) / rows;
  for (let i = 0; i < n; i++) {
    const lit = Math.round(f.bands[i] * rows);
    const pk = Math.min(rows - 1, Math.round(f.peaks[i] * rows));
    const x = i * (bw + gap);
    for (let r = 0; r < rows; r++) {
      const hc = r / rows < 0.6 ? 140 : r / rows < 0.85 ? 48 : 2;
      const y = f.h - (r + 1) * bh - r * gap;
      ctx.fillStyle = r < lit ? `hsl(${hc},85%,55%)` : r === pk && pk > 0 ? `hsl(${hc},90%,72%)` : `hsla(${hc},40%,50%,0.09)`;
      ctx.fillRect(x, y, bw, bh);
    }
  }
};

const horizonte = (): Draw => {
  let z = 0;
  return (ctx, f) => {
    const hz = f.h * 0.62;
    const cx = f.w / 2;
    z = (z + f.dt * 0.00045 * (1 + f.energy * 2.5)) % 1;
    const sr = Math.min(f.w, f.h) * 0.42 * (1 + f.bass * 0.1);
    const sun = ctx.createLinearGradient(0, hz - sr, 0, hz);
    sun.addColorStop(0, C(f, 55, 70));
    sun.addColorStop(1, C(f, -35, 58));
    ctx.fillStyle = sun;
    for (let y = Math.floor(hz - sr); y < hz; y += 2) {
      const up = (hz - y) / sr;
      if (up < 0.55 && ((up * 22) % 2) < (0.55 - up) * 2.2) continue;
      const half = Math.sqrt(Math.max(0, sr * sr - (hz - y) ** 2));
      ctx.fillRect(cx - half, y, half * 2, 2);
    }
    const glow = ctx.createRadialGradient(cx, hz, sr * 0.6, cx, hz, sr * 1.8);
    glow.addColorStop(0, C(f, -20, 60, 0.25 + f.bass * 0.3));
    glow.addColorStop(1, C(f, -20, 60, 0));
    ctx.fillStyle = glow;
    ctx.fillRect(0, 0, f.w, hz);
    const full = mirror(f.bands);
    const pts = full.map((v, i) => [(i / (full.length - 1)) * f.w, hz - 2 - v * f.h * 0.17] as [number, number]);
    ctx.beginPath();
    ctx.moveTo(0, hz);
    curve(ctx, pts);
    ctx.lineTo(f.w, hz);
    ctx.closePath();
    ctx.fillStyle = C(f, -60, 9, 0.88);
    ctx.fill();
    ctx.beginPath();
    ctx.moveTo(pts[0][0], pts[0][1]);
    curve(ctx, pts);
    ctx.strokeStyle = C(f, -40, 68);
    ctx.lineWidth = 2;
    ctx.stroke();
    ctx.fillStyle = "rgba(0,0,0,0.45)";
    ctx.fillRect(0, hz, f.w, f.h - hz);
    ctx.strokeStyle = C(f, -40, 62, 0.75);
    ctx.lineWidth = 1.3;
    for (let k = 0; k < 10; k++) {
      const t = (k + z) / 10;
      const y = hz + (f.h - hz) * t * t;
      ctx.globalAlpha = Math.min(1, t * 1.6);
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(f.w, y);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
    for (let k = -12; k <= 12; k++) {
      ctx.beginPath();
      ctx.moveTo(cx + k * (f.w / 14) * 0.06, hz);
      ctx.lineTo(cx + k * (f.w / 14) * 1.6, f.h);
      ctx.stroke();
    }
  };
};

export const STYLES: { id: string; nome: string; make: () => Draw }[] = [
  { id: "anel", nome: "Anel", make: anel },
  { id: "horizonte", nome: "Horizonte", make: horizonte },
  { id: "particulas", nome: "Partículas", make: particulas },
  { id: "ondas", nome: "Ondas", make: ondas },
  { id: "espelho", nome: "Espelho", make: espelho },
  { id: "osciloscopio", nome: "Osciloscópio", make: osciloscopio },
  { id: "cascata", nome: "Cascata", make: cascata },
  { id: "leds", nome: "LEDs", make: leds },
  { id: "barras", nome: "Barras", make: barras },
];

export function hueOf([r, g, b]: [number, number, number]): { hue: number; sat: number } {
  const mx = Math.max(r, g, b) / 255;
  const mn = Math.min(r, g, b) / 255;
  const d = mx - mn;
  if (d < 0.12) return { hue: 165, sat: 70 };
  let h = mx === r / 255 ? ((g - b) / 255 / d) % 6 : mx === g / 255 ? (b - r) / 255 / d + 2 : (r - g) / 255 / d + 4;
  h *= 60;
  return { hue: (h + 360) % 360, sat: 80 };
}
