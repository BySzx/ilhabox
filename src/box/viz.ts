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

type Sky = { hue?: number; stars?: boolean; moon?: boolean; city?: boolean };

/** Fixed pseudo-random numbers, so a skyline or a star field is the same every frame. */
const seeded = (seed: number) => () => {
  seed = (seed * 16807) % 2147483647;
  return (seed - 1) / 2147483646;
};

const horizonte = (sky: Sky = {}) => (): Draw => {
  let z = 0;
  let t = 0;
  const rnd = seeded(7);
  const stars = Array.from({ length: 90 }, () => ({ x: rnd(), y: rnd(), s: 0.6 + rnd() * 1.6, p: rnd() * 6 }));
  const city = Array.from({ length: 26 }, () => ({ w: 0.6 + rnd() * 0.9, base: 0.25 + rnd() * 0.75, lit: Array.from({ length: 40 }, () => rnd() < 0.45) }));
  return (ctx, g) => {
    const f = sky.hue == null ? g : { ...g, hue: sky.hue, sat: 90 };
    t += f.dt;
    const hz = f.h * 0.62;
    const cx = f.w / 2;
    z = (z + f.dt * 0.00045 * (1 + f.energy * 2.5)) % 1;
    if (sky.stars) {
      for (const st of stars) {
        const y = st.y * hz * 0.92;
        ctx.fillStyle = `rgba(255,255,255,${(0.25 + 0.35 * Math.sin(t / 700 + st.p)) * (1 + f.bass)})`;
        ctx.fillRect(st.x * f.w, y, st.s, st.s);
      }
    }
    if (sky.moon) {
      const mr = Math.min(f.w, f.h) * 0.13 * (1 + f.bass * 0.08);
      const mx = f.w * 0.72;
      const my = hz * 0.38;
      const glow = ctx.createRadialGradient(mx, my, mr * 0.8, mx, my, mr * 3.2);
      glow.addColorStop(0, C(f, 0, 70, 0.35 + f.bass * 0.3));
      glow.addColorStop(1, C(f, 0, 70, 0));
      ctx.fillStyle = glow;
      ctx.fillRect(mx - mr * 3.2, my - mr * 3.2, mr * 6.4, mr * 6.4);
      const face = ctx.createRadialGradient(mx - mr * 0.3, my - mr * 0.3, 0, mx, my, mr);
      face.addColorStop(0, "#fff");
      face.addColorStop(1, C(f, 10, 82));
      ctx.fillStyle = face;
      ctx.beginPath();
      ctx.arc(mx, my, mr, 0, Math.PI * 2);
      ctx.fill();
    } else {
      const sr = Math.min(f.w, f.h) * 0.42 * (1 + f.bass * 0.1);
      const sun = ctx.createLinearGradient(0, hz - sr, 0, hz);
      sun.addColorStop(0, C(f, 55, 70));
      sun.addColorStop(1, C(f, -35, 58));
      ctx.fillStyle = sun;
      for (let y = Math.floor(hz - sr); y < hz; y += 2) {
        const up = (hz - y) / sr;
        if (up < 0.55 && (up * 22) % 2 < (0.55 - up) * 2.2) continue;
        const half = Math.sqrt(Math.max(0, sr * sr - (hz - y) ** 2));
        ctx.fillRect(cx - half, y, half * 2, 2);
      }
      const glow = ctx.createRadialGradient(cx, hz, sr * 0.6, cx, hz, sr * 1.8);
      glow.addColorStop(0, C(f, -20, 60, 0.25 + f.bass * 0.3));
      glow.addColorStop(1, C(f, -20, 60, 0));
      ctx.fillStyle = glow;
      ctx.fillRect(0, 0, f.w, hz);
    }
    const full = mirror(f.bands);
    if (sky.city) {
      const total = city.reduce((a, b) => a + b.w, 0);
      let x = 0;
      city.forEach((b, i) => {
        const bw = (b.w / total) * f.w;
        const v = full[Math.floor((i / city.length) * full.length)];
        const bh = f.h * (0.06 + b.base * 0.1 + v * 0.22);
        ctx.fillStyle = C(f, -60, 8, 0.97);
        ctx.fillRect(x + 1, hz - bh, bw - 2, bh);
        ctx.fillStyle = C(f, -45, 66, 0.9);
        ctx.fillRect(x + 1, hz - bh, bw - 2, 2);
        const cols = Math.max(1, Math.floor((bw - 6) / 6));
        const rows = Math.floor((bh - 8) / 7);
        for (let r = 0; r < rows; r++)
          for (let c = 0; c < cols; c++) {
            if (!b.lit[(r * cols + c) % b.lit.length]) continue;
            ctx.fillStyle = `hsla(${(f.hue + 40) % 360},90%,${60 + v * 25}%,${0.35 + v * 0.6})`;
            ctx.fillRect(x + 4 + c * 6, hz - bh + 6 + r * 7, 3, 3);
          }
        x += bw;
      });
    } else {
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
    }
    ctx.fillStyle = "rgba(0,0,0,0.45)";
    ctx.fillRect(0, hz, f.w, f.h - hz);
    ctx.strokeStyle = C(f, -40, 62, 0.75);
    ctx.lineWidth = 1.3;
    for (let k = 0; k < 10; k++) {
      const p = (k + z) / 10;
      const y = hz + (f.h - hz) * p * p;
      ctx.globalAlpha = Math.min(1, p * 1.6);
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

const tunel = (): Draw => {
  let z = 0;
  let rot = 0;
  return (ctx, f) => {
    z = (z + f.dt * 0.0006 * (1 + f.energy * 3)) % 1;
    rot += f.dt * 0.00025 + (f.beat ? 0.12 : 0);
    const cx = f.w / 2;
    const cy = f.h / 2;
    const maxR = Math.hypot(f.w, f.h) * 0.6;
    const rings = 16;
    const n = f.bands.length;
    ctx.globalCompositeOperation = "lighter";
    for (let k = 0; k < rings; k++) {
      const d = (k + z) / rings;
      const band = f.bands[Math.min(n - 1, Math.floor((1 - d) * n))] ?? 0;
      const r = maxR * d ** 2.3 * (1 + band * 0.35);
      if (r < 3) continue;
      ctx.strokeStyle = C(f, k * 16, 62, Math.min(1, d * 1.4));
      ctx.lineWidth = 1 + d * 4;
      ctx.beginPath();
      for (let s = 0; s <= 6; s++) {
        const a = rot * (1 + k * 0.04) + (s / 6) * Math.PI * 2;
        const x = cx + Math.cos(a) * r;
        const y = cy + Math.sin(a) * r;
        if (s) ctx.lineTo(x, y);
        else ctx.moveTo(x, y);
      }
      ctx.stroke();
    }
    const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, 40 + f.bass * 60);
    g.addColorStop(0, C(f, 0, 80, 0.8));
    g.addColorStop(1, C(f, 0, 60, 0));
    ctx.fillStyle = g;
    ctx.fillRect(cx - 100, cy - 100, 200, 200);
    ctx.globalCompositeOperation = "source-over";
  };
};

const galaxia = (): Draw => {
  const rnd = seeded(42);
  const gauss = () => (rnd() + rnd() + rnd() - 1.5) / 1.5;
  const stars = Array.from({ length: 520 }, () => ({ arm: Math.floor(rnd() * 3), r: rnd() ** 0.7, off: gauss() * 0.45, s: 0.8 + rnd() * 1.8 }));
  let rot = 0;
  return (ctx, f) => {
    rot += f.dt * 0.00012 * (1 + f.energy * 2.5);
    const cx = f.w / 2;
    const cy = f.h / 2;
    const R = Math.min(f.w * 0.48, f.h * 0.9);
    const n = f.bands.length;
    ctx.globalCompositeOperation = "lighter";
    for (const st of stars) {
      const th = (st.arm * Math.PI * 2) / 3 + st.r * 4.2 + rot + st.off * (1 - st.r * 0.5);
      const band = f.bands[Math.min(n - 1, Math.floor(st.r * n))] ?? 0;
      const x = cx + Math.cos(th) * st.r * R;
      const y = cy + Math.sin(th) * st.r * R * 0.5;
      const sz = st.s * (1 + band * 1.4);
      ctx.fillStyle = C(f, st.r * 90 - 20, 60 + band * 30, 0.25 + band * 0.75);
      ctx.fillRect(x - sz / 2, y - sz / 2, sz, sz);
    }
    const core = ctx.createRadialGradient(cx, cy, 0, cx, cy, R * (0.16 + f.bass * 0.12));
    core.addColorStop(0, "rgba(255,255,255,0.95)");
    core.addColorStop(0.3, C(f, -20, 70, 0.6));
    core.addColorStop(1, C(f, -20, 60, 0));
    ctx.fillStyle = core;
    ctx.fillRect(cx - R, cy - R, R * 2, R * 2);
    ctx.globalCompositeOperation = "source-over";
  };
};

const dobra = (): Draw => {
  const st = Array.from({ length: 320 }, () => ({ x: Math.random() * 2 - 1, y: Math.random() * 2 - 1, z: Math.random() }));
  return (ctx, f) => {
    const cx = f.w / 2;
    const cy = f.h / 2;
    const speed = 0.00012 + f.energy * 0.0011 + (f.beat ? 0.0025 : 0);
    ctx.lineCap = "round";
    for (const s of st) {
      const pz = s.z;
      s.z -= speed * f.dt;
      if (s.z <= 0.02) {
        s.x = Math.random() * 2 - 1;
        s.y = Math.random() * 2 - 1;
        s.z = 1;
        continue;
      }
      const tail = Math.min(1, pz + speed * f.dt * 2.5);
      const x = cx + (s.x / s.z) * f.w * 0.18;
      const y = cy + (s.y / s.z) * f.h * 0.3;
      const tx = cx + (s.x / tail) * f.w * 0.18;
      const ty = cy + (s.y / tail) * f.h * 0.3;
      ctx.strokeStyle = C(f, s.z * 80, 78, Math.min(1, (1 - s.z) * 1.3));
      ctx.lineWidth = (1 - s.z) * 3;
      ctx.beginPath();
      ctx.moveTo(tx, ty);
      ctx.lineTo(x, y);
      ctx.stroke();
    }
  };
};

const pulsar = (): Draw => {
  const rows: number[][] = [];
  let acc = 0;
  const N = 28;
  return (ctx, f) => {
    acc += f.dt;
    if (acc > 70 || !rows.length) {
      acc = 0;
      const full = mirror(f.bands);
      rows.unshift(Array.from({ length: 64 }, (_, i) => {
        const p = i / 63;
        const env = Math.exp(-(((p - 0.5) / 0.17) ** 2));
        return (full[Math.floor(p * (full.length - 1))] * 0.9 + Math.random() * 0.12) * env + Math.random() * 0.015;
      }));
      if (rows.length > N) rows.pop();
    }
    const left = f.w * 0.1;
    const right = f.w * 0.9;
    const gap = (f.h * 0.78) / N;
    for (let j = rows.length - 1; j >= 0; j--) {
      const y0 = f.h - 8 - j * gap;
      const pts = rows[j].map((v, i) => [left + (i / 63) * (right - left), y0 - v * f.h * 0.32] as [number, number]);
      ctx.beginPath();
      ctx.moveTo(left, y0);
      curve(ctx, pts);
      ctx.lineTo(right, y0);
      ctx.fillStyle = "#08080a";
      ctx.fill();
      ctx.beginPath();
      ctx.moveTo(pts[0][0], pts[0][1]);
      curve(ctx, pts);
      ctx.strokeStyle = j === 0 ? C(f, 0, 80) : `rgba(255,255,255,${0.9 - (j / N) * 0.55})`;
      ctx.lineWidth = j === 0 ? 2 : 1.3;
      ctx.stroke();
    }
  };
};

const vinil = (): Draw => {
  let rot = 0;
  return (ctx, f) => {
    rot += f.dt * (f.energy > 0.03 ? 0.0035 : 0.0006);
    const R = Math.min(f.w * 0.36, f.h * 0.45);
    const cx = f.w * 0.44;
    const cy = f.h / 2;
    const full = mirror(f.bands);
    const m = full.length;
    ctx.globalCompositeOperation = "lighter";
    ctx.lineCap = "round";
    for (let k = 0; k < m; k++) {
      const a0 = (k / m) * Math.PI * 2 - Math.PI / 2;
      ctx.strokeStyle = C(f, (k / m) * 140, 62, 0.25 + full[k] * 0.75);
      ctx.lineWidth = 3 + full[k] * 12;
      ctx.beginPath();
      ctx.arc(cx, cy, R + 10 + full[k] * 6, a0 + 0.02, a0 + (Math.PI * 2) / m - 0.02);
      ctx.stroke();
    }
    ctx.globalCompositeOperation = "source-over";
    ctx.fillStyle = "#0b0b0d";
    ctx.beginPath();
    ctx.arc(cx, cy, R, 0, Math.PI * 2);
    ctx.fill();
    ctx.lineWidth = 1;
    for (let g = 0.42; g < 0.98; g += 0.05) {
      ctx.strokeStyle = `rgba(255,255,255,${0.04 + (g * 37 % 1) * 0.04})`;
      ctx.beginPath();
      ctx.arc(cx, cy, R * g, 0, Math.PI * 2);
      ctx.stroke();
    }
    const shine = ctx.createConicGradient?.(-0.6, cx, cy);
    if (shine) {
      shine.addColorStop(0, "rgba(255,255,255,0)");
      shine.addColorStop(0.08, "rgba(255,255,255,0.12)");
      shine.addColorStop(0.16, "rgba(255,255,255,0)");
      shine.addColorStop(0.5, "rgba(255,255,255,0)");
      shine.addColorStop(0.58, "rgba(255,255,255,0.1)");
      shine.addColorStop(0.66, "rgba(255,255,255,0)");
      shine.addColorStop(1, "rgba(255,255,255,0)");
      ctx.fillStyle = shine;
      ctx.beginPath();
      ctx.arc(cx, cy, R, 0, Math.PI * 2);
      ctx.fill();
    }
    const lr = R * 0.36;
    ctx.save();
    ctx.beginPath();
    ctx.arc(cx, cy, lr, 0, Math.PI * 2);
    ctx.clip();
    ctx.translate(cx, cy);
    ctx.rotate(rot);
    if (f.img?.complete && f.img.naturalWidth) ctx.drawImage(f.img, -lr, -lr, lr * 2, lr * 2);
    else {
      ctx.fillStyle = C(f, 0, 50);
      ctx.fillRect(-lr, -lr, lr * 2, lr * 2);
      ctx.fillStyle = "rgba(255,255,255,0.6)";
      ctx.fillRect(-lr * 0.5, -lr * 0.12, lr, 3);
    }
    ctx.restore();
    ctx.fillStyle = "#000";
    ctx.beginPath();
    ctx.arc(cx, cy, 4, 0, Math.PI * 2);
    ctx.fill();
    const px = cx + R * 1.12;
    const py = cy - R * 0.85;
    const arm = 0.5 + Math.sin(rot * 0.02) * 0.02 + f.bass * 0.015;
    const nx = px - Math.sin(arm) * R * 1.15;
    const ny = py + Math.cos(arm) * R * 1.15;
    ctx.strokeStyle = "#cfd2d8";
    ctx.lineWidth = 4;
    ctx.beginPath();
    ctx.moveTo(px, py);
    ctx.lineTo(nx, ny);
    ctx.stroke();
    ctx.fillStyle = "#cfd2d8";
    ctx.fillRect(nx - 6, ny - 4, 12, 14);
    ctx.fillStyle = "#3a3d44";
    ctx.beginPath();
    ctx.arc(px, py, 11, 0, Math.PI * 2);
    ctx.fill();
  };
};

const aurora = (): Draw => {
  let phase = 0;
  const rnd = seeded(99);
  const stars = Array.from({ length: 60 }, () => ({ x: rnd(), y: rnd() * 0.9, s: 0.6 + rnd() * 1.2 }));
  return (ctx, f) => {
    phase += f.dt * 0.0005 * (1 + f.energy);
    ctx.fillStyle = "rgba(255,255,255,0.5)";
    for (const s of stars) ctx.fillRect(s.x * f.w, s.y * f.h, s.s, s.s);
    const n = f.bands.length;
    ctx.globalCompositeOperation = "lighter";
    for (let L = 0; L < 4; L++) {
      const g = ctx.createLinearGradient(0, f.h * 0.05, 0, f.h * 0.95);
      g.addColorStop(0, C(f, L * 35 - 30, 60, 0));
      g.addColorStop(0.45, C(f, L * 35 - 30, 62, 0.22));
      g.addColorStop(0.75, C(f, L * 35, 70, 0.32));
      g.addColorStop(1, C(f, L * 35, 60, 0));
      ctx.fillStyle = g;
      for (let x = 0; x < f.w; x += 5) {
        const band = f.bands[Math.min(n - 1, Math.floor((x / f.w) * n))] ?? 0;
        const yc = f.h * (0.62 + L * 0.06) + Math.sin(x * 0.007 + phase * (1 + L * 0.35) + L * 1.7) * f.h * 0.1;
        const hgt = f.h * (0.18 + band * 0.45) * (1 - L * 0.12);
        ctx.fillRect(x, yc - hgt, 4, hgt);
      }
    }
    ctx.globalCompositeOperation = "source-over";
  };
};

const matrix = (): Draw => {
  const glyphs = "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホ0123456789".split("");
  let off: HTMLCanvasElement | null = null;
  let drops: number[] = [];
  const cell = 14;
  return (ctx, f) => {
    const w = Math.round(f.w);
    const h = Math.round(f.h);
    if (!off || off.width !== w || off.height !== h) {
      off = document.createElement("canvas");
      off.width = w;
      off.height = h;
      drops = Array.from({ length: Math.floor(w / cell) }, () => Math.random() * -h);
    }
    const o = off.getContext("2d");
    if (!o) return;
    o.globalCompositeOperation = "destination-out";
    o.fillStyle = `rgba(0,0,0,${Math.min(0.5, 0.06 * (f.dt / 16.7))})`;
    o.fillRect(0, 0, w, h);
    o.globalCompositeOperation = "source-over";
    o.font = `${cell - 1}px monospace`;
    const n = f.bands.length;
    drops.forEach((y, i) => {
      const band = f.bands[Math.min(n - 1, Math.floor((i / drops.length) * n))] ?? 0;
      const ny = y + (0.03 + band * 0.32) * f.dt;
      if (Math.floor(ny / cell) !== Math.floor(y / cell) && ny > 0) {
        const ch = glyphs[(Math.random() * glyphs.length) | 0];
        const row = Math.floor(ny / cell) * cell;
        o.fillStyle = C(f, 0, 55, 0.9);
        o.fillText(ch, i * cell, row - cell);
        o.fillStyle = "#e9fff5";
        o.fillText(glyphs[(Math.random() * glyphs.length) | 0], i * cell, row);
      }
      drops[i] = ny > h + cell * 4 && Math.random() < 0.08 ? Math.random() * -h * 0.3 : ny;
    });
    ctx.drawImage(off, 0, 0, f.w, f.h);
  };
};

type B = { x: number; y: number; r: number; vy: number; hue: number; ph: number };
const bolhas = (): Draw => {
  const bs: B[] = [];
  return (ctx, f) => {
    const k = f.dt / 16.7;
    const add = (big: boolean) => bs.push({ x: Math.random() * f.w, y: f.h + 20, r: (big ? 14 : 3) + Math.random() * (big ? 22 : 9) * (0.6 + f.bass), vy: 0.5 + Math.random() * 1.4 + f.energy * 2, hue: f.hue - 30 + Math.random() * 90, ph: Math.random() * 6 });
    if (Math.random() < f.energy * 1.6 * k) add(false);
    if (f.beat) for (let i = 0; i < 3; i++) add(true);
    if (bs.length > 140) bs.splice(0, bs.length - 140);
    ctx.globalCompositeOperation = "lighter";
    for (let i = bs.length - 1; i >= 0; i--) {
      const b = bs[i];
      b.y -= b.vy * k * (1 + f.bass);
      b.ph += 0.05 * k;
      b.x += Math.sin(b.ph) * 0.6 * k;
      if (b.y < -b.r * 2) {
        bs.splice(i, 1);
        continue;
      }
      ctx.fillStyle = `hsla(${b.hue},${f.sat}%,60%,0.12)`;
      ctx.strokeStyle = `hsla(${b.hue},${f.sat}%,72%,0.75)`;
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.arc(b.x, b.y, b.r, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
      ctx.fillStyle = "rgba(255,255,255,0.7)";
      ctx.fillRect(b.x - b.r * 0.45, b.y - b.r * 0.5, Math.max(1.5, b.r * 0.18), Math.max(1.5, b.r * 0.18));
    }
    ctx.globalCompositeOperation = "source-over";
  };
};

export const STYLES: { id: string; nome: string; make: () => Draw }[] = [
  { id: "horizonte", nome: "Horizonte", make: horizonte() },
  { id: "por-do-sol", nome: "Pôr do sol", make: horizonte({ hue: 320, stars: true }) },
  { id: "noite", nome: "Noite", make: horizonte({ hue: 215, stars: true, moon: true }) },
  { id: "cidade", nome: "Cidade", make: horizonte({ hue: 300, stars: true, city: true }) },
  { id: "cidade-capa", nome: "Cidade (capa)", make: horizonte({ city: true }) },
  { id: "anel", nome: "Anel", make: anel },
  { id: "vinil", nome: "Vinil", make: vinil },
  { id: "tunel", nome: "Túnel", make: tunel },
  { id: "dobra", nome: "Dobra", make: dobra },
  { id: "galaxia", nome: "Galáxia", make: galaxia },
  { id: "pulsar", nome: "Pulsar", make: pulsar },
  { id: "aurora", nome: "Aurora", make: aurora },
  { id: "particulas", nome: "Partículas", make: particulas },
  { id: "bolhas", nome: "Bolhas", make: bolhas },
  { id: "ondas", nome: "Ondas", make: ondas },
  { id: "espelho", nome: "Espelho", make: espelho },
  { id: "osciloscopio", nome: "Osciloscópio", make: osciloscopio },
  { id: "matrix", nome: "Matrix", make: matrix },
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
