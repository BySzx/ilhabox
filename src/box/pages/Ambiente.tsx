import { Droplets, Wind } from "lucide-solid";
import { For, Show, type JSX } from "solid-js";
import { clima, hhmm, now } from "../../lib/state";
import { CondIcon } from "../Clima";

/** Proverbs, one a day. */
const FRASES = [
  "Devagar se vai ao longe.",
  "Água mole em pedra dura, tanto bate até que fura.",
  "Quem não arrisca, não petisca.",
  "De grão em grão, a galinha enche o papo.",
  "Mais vale um pássaro na mão do que dois voando.",
  "A pressa é inimiga da perfeição.",
  "Quem tem boca vai a Roma.",
  "Depois da tempestade vem a bonança.",
  "Cada dia é um novo começo.",
  "O pior cego é o que não quer ver.",
  "Uma andorinha só não faz verão.",
  "Quem semeia vento colhe tempestade.",
  "Não deixe para amanhã o que pode fazer hoje.",
  "Em terra de cego, quem tem um olho é rei.",
  "Antes tarde do que nunca.",
  "Quem espera sempre alcança.",
  "A união faz a força.",
  "Nada como um dia após o outro.",
  "Pergunte e você aprenderá.",
  "Feito é melhor que perfeito.",
  "Quem sabe faz a hora, não espera acontecer.",
  "Cautela e caldo de galinha não fazem mal a ninguém.",
  "Cada um sabe onde o sapato aperta.",
  "Gentileza gera gentileza.",
  "Errar é humano; insistir no erro já é outra coisa.",
  "Um passo de cada vez.",
  "Melhor prevenir do que remediar.",
  "O combinado não sai caro.",
  "Quem avisa amigo é.",
  "Hoje é dia de fazer bem feito.",
];

const SYNODIC = 29.530588853;
const NEW_MOON = Date.UTC(2000, 0, 6, 18, 14);

/** Fraction of the lunar month (0 new, 0.5 full). */
const moonAge = (t: number) => ((((t - NEW_MOON) / 86_400_000) % SYNODIC) + SYNODIC) % SYNODIC / SYNODIC;

function moonName(f: number): string {
  if (f < 0.03 || f > 0.97) return "Lua nova";
  if (f < 0.22) return "Crescente";
  if (f < 0.28) return "Quarto crescente";
  if (f < 0.47) return "Crescente gibosa";
  if (f < 0.53) return "Lua cheia";
  if (f < 0.72) return "Minguante gibosa";
  if (f < 0.78) return "Quarto minguante";
  return "Minguante";
}

/** Lit part of the moon as seen from the southern hemisphere (mirror of the northern drawing). */
function moonPath(f: number, r: number): string {
  const rx = Math.abs(Math.cos(2 * Math.PI * f)) * r;
  const waxing = f < 0.5;
  const crescent = waxing ? f < 0.25 : f > 0.75;
  const outer = waxing ? 1 : 0;
  const inner = waxing ? (crescent ? 0 : 1) : crescent ? 1 : 0;
  return `M ${r} 0 A ${r} ${r} 0 0 ${outer} ${r} ${2 * r} A ${rx} ${r} 0 0 ${inner} ${r} 0 Z`;
}

function Moon(p: { size: number }): JSX.Element {
  const f = () => moonAge(now());
  const r = () => p.size / 2;
  return (
    <svg width={p.size} height={p.size} viewBox={`0 0 ${p.size} ${p.size}`} class="moon">
      <circle cx={r()} cy={r()} r={r() - 0.5} fill="#1f2230" stroke="rgba(255,255,255,0.12)" />
      <Show when={f() > 0.015 && f() < 0.985}>
        <path d={moonPath(f(), r())} fill="#e9e4d8" transform={`translate(${p.size} 0) scale(-1 1)`} />
      </Show>
    </svg>
  );
}

function AnalogClock(): JSX.Element {
  const d = () => new Date(now());
  const sec = () => d().getSeconds() + d().getMilliseconds() / 1000;
  const min = () => d().getMinutes() + sec() / 60;
  const hr = () => (d().getHours() % 12) + min() / 60;
  const hand = (deg: number, len: number, w: number, color: string) => (
    <line x1="100" y1="100" x2={100 + len * Math.sin((deg * Math.PI) / 180)} y2={100 - len * Math.cos((deg * Math.PI) / 180)} stroke={color} stroke-width={w} stroke-linecap="round" />
  );
  return (
    <svg viewBox="0 0 200 200" class="analog">
      <circle cx="100" cy="100" r="96" fill="rgba(255,255,255,0.03)" stroke="rgba(255,255,255,0.1)" stroke-width="2" />
      <For each={Array.from({ length: 60 }, (_, i) => i)}>
        {(i) => {
          const big = i % 5 === 0;
          const a = (i * 6 * Math.PI) / 180;
          const r1 = big ? 80 : 86;
          return <line x1={100 + r1 * Math.sin(a)} y1={100 - r1 * Math.cos(a)} x2={100 + 90 * Math.sin(a)} y2={100 - 90 * Math.cos(a)} stroke={big ? "rgba(255,255,255,0.7)" : "rgba(255,255,255,0.18)"} stroke-width={big ? 2.5 : 1} />;
        }}
      </For>
      <For each={[12, 3, 6, 9]}>
        {(n) => {
          const a = (n * 30 * Math.PI) / 180;
          return (
            <text x={100 + 66 * Math.sin(a)} y={100 - 66 * Math.cos(a) + 6} text-anchor="middle" class="analog-num">
              {n}
            </text>
          );
        }}
      </For>
      {hand(hr() * 30, 46, 5, "#fff")}
      {hand(min() * 6, 70, 3.5, "#fff")}
      {hand(sec() * 6, 78, 1.5, "#f472b6")}
      <circle cx="100" cy="100" r="4.5" fill="#f472b6" />
    </svg>
  );
}

function SunCard(): JSX.Element {
  const sol = () => clima()?.sol;
  const frac = () => {
    const s = sol();
    if (!s?.nascer || !s.por) return null;
    return (now() - s.nascer) / (s.por - s.nascer);
  };
  const light = () => {
    const s = sol();
    if (!s?.nascer || !s.por) return "";
    const m = Math.round((s.por - s.nascer) / 60000);
    return `${Math.floor(m / 60)} h ${m % 60} min de luz`;
  };
  const sunAt = () => {
    const f = Math.max(0, Math.min(1, frac() ?? 0));
    return { x: 20 + 160 * f, y: 88 - Math.sin(Math.PI * f) * 70 };
  };
  return (
    <div class="card sun-card">
      <span class="label">Sol e lua</span>
      <svg viewBox="0 0 200 96" class="sun-arc">
        <path d="M 20 88 A 80 70 0 0 1 180 88" fill="none" stroke="rgba(255,255,255,0.15)" stroke-dasharray="3 4" />
        <line x1="10" y1="88" x2="190" y2="88" stroke="rgba(255,255,255,0.12)" />
        <Show when={frac() != null && frac()! >= 0 && frac()! <= 1}>
          <circle cx={sunAt().x} cy={sunAt().y} r="7" fill="#fbbf24" class="sun-dot" />
        </Show>
      </svg>
      <div class="sun-times mono">
        <span>{sol()?.nascer ? `☀ ${hhmm(sol()!.nascer!)}` : "–"}</span>
        <span class="dim small">{light()}</span>
        <span>{sol()?.por ? hhmm(sol()!.por!) : "–"}</span>
      </div>
      <div class="moon-row">
        <Moon size={28} />
        <span>
          {moonName(moonAge(now()))} · <span class="dim">{Math.round(((1 - Math.cos(2 * Math.PI * moonAge(now()))) / 2) * 100)}% iluminada</span>
        </span>
      </div>
    </div>
  );
}

const AQI_COLOR = (a: number) => (a <= 50 ? "#a3e635" : a <= 100 ? "#facc15" : a <= 150 ? "#fb923c" : a <= 200 ? "#f87171" : "#c084fc");

export function Ambiente(): JSX.Element {
  const frase = () => {
    const d = new Date(now());
    const day = Math.floor((d.getTime() - new Date(d.getFullYear(), 0, 0).getTime()) / 86_400_000);
    return FRASES[day % FRASES.length];
  };
  const week = () => (clima()?.dias ?? []).slice(0, 7);
  const wd = (t: number, i: number) => (i === 0 ? "Hoje" : new Date(t + 12 * 3_600_000).toLocaleDateString("pt-BR", { weekday: "short" }).replace(".", ""));
  return (
    <div class="ambiente">
      <div class="card clock-card">
        <AnalogClock />
      </div>
      <SunCard />
      <div class="card quote-card">
        <span class="quote-mark">“</span>
        <p>{frase()}</p>
      </div>
      <div class="card air-card">
        <span class="label">Qualidade do ar</span>
        <Show when={clima()?.ar} fallback={<span class="dim small">sem leitura</span>}>
          {(a) => (
            <>
              <div class="air-main">
                <b class="mono" style={{ color: AQI_COLOR(a().aqi) }}>{a().aqi}</b>
                <span>{a().nivel}</span>
              </div>
              <div class="air-chips mono">
                <span>PM2.5 {a().pm25 ?? "–"}</span>
                <span>PM10 {a().pm10 ?? "–"}</span>
                <span>O₃ {a().o3 ?? "–"}</span>
                <span>NO₂ {a().no2 ?? "–"}</span>
              </div>
            </>
          )}
        </Show>
        <Show when={clima()?.vento != null || clima()?.umidade != null}>
          <span class="dim small air-extra">
            <Wind size={12} /> {clima()?.vento ?? "–"} km/h · umidade {clima()?.umidade ?? "–"}%
          </span>
        </Show>
      </div>
      <div class="card week-card">
        <span class="label">Próximos 7 dias</span>
        <div class="week">
          <For each={week()} fallback={<span class="dim small">sem previsão ainda</span>}>
            {(d, i) => (
              <div class="wday">
                <span class="dim small">{wd(d.t, i())}</span>
                <CondIcon cond={d.cond ?? undefined} size={24} />
                <b class="mono">{d.max ?? "–"}°</b>
                <span class="dim mono small">{d.min ?? "–"}°</span>
                <span class="wrain small">
                  <Show when={(d.chuva ?? 0) >= 20}>
                    <Droplets size={10} /> {Math.round(d.chuva!)}%
                  </Show>
                </span>
              </div>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
