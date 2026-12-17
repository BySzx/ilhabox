// Fake data for looking at the screens in a browser (?demo). Never used by the real app.
import type { Config, Entry, Media, WMsg } from "./state";

type Fire = (topic: string, v: unknown) => void;
let fire: Fire = () => undefined;
let entries: Entry[] = [];
let config: Config;

const at = (h: number, m: number): number => {
  const d = new Date();
  d.setHours(h, m, 0, 0);
  return d.getTime();
};

function publish(): void {
  fire("work", { entries });
}

const startOfDayMs = (t: number) => { const d = new Date(t); d.setHours(0, 0, 0, 0); return d.getTime(); };

export function seed(f: Fire): void {
  fire = f;
  (window as unknown as { __fire: Fire }).__fire = f;
  const now = Date.now();
  const mk = (id: number, tipo: string, ticket: string, desc: string, segs: [number, number | null][], done: boolean, sent = false): Entry => ({
    id, tipo, ticket, desc, segs: segs.map(([s, e]) => ({ s, e, sent })), done, sent, start: segs[0][0], end: done ? segs[segs.length - 1][1] : null,
  });
  entries = [
    mk(1, "Ticket", "48211", "Cliente sem acesso ao módulo financeiro, senha resetada", [[at(8, 4), at(8, 41)]], true, true),
    mk(2, "Curso", "", "curso sql rhgestor", [[at(13, 35), at(13, 45)]], false),
    mk(3, "WhatsApp", "", "dúvida sobre status inativo plano de ação", [[at(13, 48), at(14, 10)]], true),
    mk(4, "Reunião", "", "levantamento de requisitos", [[now - 23 * 60000 - 17000, null]], false),
  ];
  config = {
    nome: "Fulano",
    empresa: "EasyPac",
    canal: "teste",
    climaLat: null, climaLon: null, climaNome: "",
    atalhosOrdem: [], atalhosOcultos: [],
    regras: ["musica", "whats", "reuniao", "ticket", "noite"], regrasPausaAte: 0,
    atalhos: [
      { id: "saudacao", nome: "Saudação", tipo: "texto", valor: "Olá! Tudo bem?", colar: true, cor: "#34d399" },
      { id: "aguarde", nome: "Pedir um momento", tipo: "texto", valor: "Só um momento…", colar: true, cor: "#60a5fa" },
      { id: "print", nome: "Pedir print", tipo: "texto", valor: "Consegue me enviar um print?", colar: true, cor: "#f59e0b" },
      { id: "encerrar", nome: "Encerramento", tipo: "texto", valor: "Ficou alguma dúvida?", colar: true, cor: "#a78bfa" },
      { id: "acesso", nome: "Acesso remoto", tipo: "programa", valor: "C:\\anydesk.exe", colar: false, cor: "#f472b6" },
    ],
    modelo: "{inicio} às {fim} ({duracao}) · {atividade}\n{descricao}",
    tipos: ["Ticket", "WhatsApp", "Reunião", "Curso", "Dúvida interna", "Outro"],
    metaMin: 480, abrirAoConectar: true, painelPc: true, easypacPacote: "", inicioTurno: "08:00", fimTurno: "18:00", mouseLado: "direita",
    movideskPalavra: "movidesk", lembreteMin: 10, lembreteLongoMin: 120, whatsMin: 2, pausarAoTravar: true, juntarPausaMin: 10, buracoMin: 15,
    checklists: [
      { nome: "Erro de NF-e", itens: ["Certificado digital válido", "Série e numeração", "Status da SEFAZ", "Dados do destinatário"] },
      { nome: "Sem acesso", itens: ["Usuário ativo", "Senha resetada", "Permissões do perfil", "Testado com o cliente"] },
    ],
  };
  const media: Media = {
    active: true, title: "Sorry", artist: "Madonna", album: "Confessions on a Dance Floor", playing: true,
    positionMs: 52_000, durationMs: 282_000, sampledAt: now, app: "Spotify.exe",
  };
  const msgs: WMsg[] = [
    { id: 1, at: now - 40 * 60000, chat: "Suporte N2", text: "Alguém viu o chamado da Farmácia Central?", avatar: null },
    { id: 2, at: now - 18 * 60000, chat: "Marina (Comercial)", text: "Ale, o cliente da 48230 ligou de novo", avatar: null },
    { id: 3, at: now - 3 * 60000, chat: "Equipe Suporte", text: "Reunião às 14h na sala 2", avatar: null },
  ];
  fire("config", config);
  publish();
  fire("media", media);
  fire("media-art", { key: "x", dataUrl: null });
  fire("whats-history", msgs);
  fire("phone", { status: "conectado", serial: "R58N", modelo: "SM A105M", easypacs: ["br.com.easypac.monitoramento", "br.com.easypac.supervisor"], appVersao: 1, erro: "" });
  fire("update", { current: "0.1.0", version: null });
  fire("celular-bateria", { nivel: 82, carregando: true, temp: 31.2 });
  fire("agentes", {
    hooks: true,
    orquestra: true,
    lista: [
      { sessao: "a", cartao: "c2", nome: "Front", projeto: "ilhabox", fase: "esperando", desde: now - 2 * 60000, detalhe: "Claude needs your permission to use Bash", inicio_tarefa: now - 9 * 60000 },
      { sessao: "b", cartao: "c1", nome: "Maestro", projeto: "ilhabox", fase: "trabalhando", desde: now - 6 * 60000, detalhe: "Separar a tela de tickets em duas abas e revisar", inicio_tarefa: now - 6 * 60000 },
      { sessao: "c", cartao: "c3", nome: "Testes", projeto: "ilhabox", fase: "trabalhando", desde: now - 60000, detalhe: "Rodar cargo clippy e resumir os erros", inicio_tarefa: now - 60000 },
      { sessao: "d", cartao: "", nome: "", projeto: "suporte-scripts", fase: "pronto", desde: now - 25 * 60000, detalhe: "Ajustar o script de backup", inicio_tarefa: now - 40 * 60000 },
    ],
  });
  if (new URLSearchParams(location.search).has("aviso")) setTimeout(() => fire("agente-aviso", { tipo: "esperando", quem: "Front", texto: "Claude needs your permission to use Bash", sessao: "a", cartao: "c2", ts: Date.now() }), 1500);
  fire("ticket-aberto", { numero: "48230", assunto: "Erro ao emitir NF-e", em: now - 20 * 60000 });
  let k = 0;
  const sysTick = () => {
    k++;
    const w = (a: number, b: number) => Math.max(0, Math.round(a + b * Math.sin(k / 3) + Math.random() * b));
    fire("sys", {
      cpu: { nome: "Intel(R) Core(TM) i5-10400 CPU @ 2.90GHz", uso: w(18, 9), nucleos: 12 },
      gpu: { nome: "Intel(R) UHD Graphics 630", uso: w(8, 6), vram_usada: 610, vram_total: 2048 },
      ram: { usada: 9830 + w(0, 300), total: 16297 },
      rede: { desce: w(180000, 90000), sobe: w(30000, 20000), ping: 14 + (k % 5) },
      discos: [{ nome: "C:", usado: 301000, total: 476000 }, { nome: "D:", usado: 120000, total: 931000 }],
      top: [
        { nome: "chrome", cpu: 6.2, n: 23 }, { nome: "Teams", cpu: 3.4, n: 6 }, { nome: "WhatsApp", cpu: 1.8, n: 3 },
        { nome: "Code", cpu: 1.1, n: 9 }, { nome: "explorer", cpu: 0.6, n: 1 }, { nome: "ilhabox", cpu: 0.4, n: 1 },
      ],
      volume: { nivel: 42, mudo: false },
      microfone: k % 40 > 30 ? "Teams" : null,
      ligado_ha: 3 * 3600 + 25 * 60,
    });
  };
  sysTick();
  for (let i = 0; i < 40; i++) sysTick();
  setInterval(sysTick, 1000);
  fire("ponto", { matricula: "1234", salvo: true, navegador: "Brave (Default)", ultimo: { em: now - 3 * 3_600_000, msg: "Batida registrada" } });
  const h0 = Math.ceil(now / 3_600_000) * 3_600_000;
  fire("clima", {
    local: "Centro, Cidade Exemplo", origem: "windows", temp: 26.5, sensacao: 28.5, umidade: 70, vento: 12, min: 19.5, max: 28.6,
    cond: "parcial", dia: true, chuva: 40, mm: 0.4, diferenca: 1.8, em: now - 4 * 60000,
    horas: Array.from({ length: 12 }, (_, k) => ({ t: h0 + k * 3_600_000, temp: Math.round((27 - Math.abs(k - 2) * 0.8) * 10) / 10, mm: k === 3 || k === 4 ? 1.2 : 0 })),
    previsto: 26.6,
    medido: { estacao: "CIDADE EXEMPLO", km: 6, temp: 26.5, em: h0 - 3_600_000 },
    alertas: [
      { evento: "Tempestade", grau: "Perigo potencial", ate: h0 + 10 * 3_600_000, texto: "Chuva entre 20 e 30 mm/h ou até 50 mm/dia, ventos intensos (40-60 km/h) e queda de granizo." },
      { evento: "Tempestade", grau: "Perigo potencial", ate: h0 + 6 * 3_600_000, texto: "Chuva entre 20 e 30 mm/h." },
      { evento: "Acumulado de Chuva", grau: "Perigo", ate: h0 + 20 * 3_600_000, texto: "Chuva entre 50 e 100 mm/dia." },
    ],
    dias: Array.from({ length: 7 }, (_, i) => ({ t: startOfDayMs(now) + i * 86_400_000, cond: (["parcial", "chuva", "tempestade", "nublado", "sol", "sol", "parcial"] as const)[i], max: [29, 26, 24, 27, 31, 32, 30][i], min: [19, 18, 17, 18, 20, 21, 20][i], chuva: [30, 80, 90, 40, 5, 0, 10][i] })),
    sol: { nascer: startOfDayMs(now) + 5.6 * 3_600_000, por: startOfDayMs(now) + 19.1 * 3_600_000 },
    ar: { aqi: 38, nivel: "Boa", pm25: 9, pm10: 18, o3: 52, no2: 7 },
    fontes: [
      { nome: "ECMWF", ok: true, temp: 26.5, cond: "parcial" }, { nome: "NOAA GFS", ok: true, temp: 27.5, cond: "chuva" }, { nome: "DWD ICON", ok: true, temp: 25.7, cond: "parcial" },
      { nome: "CPTEC/INPE", ok: true, min: 19, max: 29 }, { nome: "INMET previsão", ok: true, min: 19, max: 28, cond: "tempestade" },
      { nome: "Aeroporto (METAR)", ok: true, temp: 22 }, { nome: "INMET avisos", ok: true },
    ],
  });
  setTimeout(() => fire("whats", { id: 4, at: Date.now(), chat: "Marina (Comercial)", text: "Consegue olhar agora?", avatar: null }), 2500);
  if (new URLSearchParams(location.search).has("sugestao"))
    setTimeout(() => fire("sugestao", {
      id: "ticket-48230", text: "Ticket #48230 aberto no Movidesk", detail: "Erro ao emitir NF-e", at: Date.now(),
      actions: [{ label: "Iniciar #48230", cmd: "work_start", args: { tipo: "Ticket", ticket: "48230", desc: "Erro ao emitir NF-e" } }, { label: "Agora não" }],
    }), 300);
}

let mixer = [
  { nome: "Spotify", volume: 80, mudo: false },
  { nome: "Chrome", volume: 100, mudo: false },
  { nome: "Teams", volume: 65, mudo: false },
  { nome: "WhatsApp", volume: 100, mudo: true },
  { nome: "Sons do sistema", volume: 50, mudo: false },
];
let vizTimer = 0;

export function demoCmd(name: string, args: Record<string, unknown>): unknown {
  const now = Date.now();
  const pauseAll = () => entries.forEach((e) => {
    const l = e.segs[e.segs.length - 1];
    if (l && l.e == null) l.e = now;
  });
  const refresh = (e: Entry) => ({ ...e, segs: e.segs.map((g) => ({ ...g })), start: e.segs[0].s, end: e.done ? e.segs[e.segs.length - 1].e : null, sent: e.segs.every((g) => g.sent) });
  if (name === "work_start") {
    pauseAll();
    entries.push({ id: entries.length + 1, tipo: String(args.tipo ?? "Ticket"), ticket: args.tipo === "Ticket" ? String(args.ticket ?? "") : "", desc: String(args.desc ?? ""), segs: [{ s: now, e: null }], done: false, sent: false, start: now, end: null });
  } else if (name === "work_add") {
    const segs = args.segs as { s: number; e: number }[];
    entries.push({ id: entries.length + 1, tipo: String(args.tipo ?? "Ticket"), ticket: String(args.ticket ?? ""), desc: String(args.desc ?? ""), segs, done: true, sent: false, start: segs[0].s, end: segs[segs.length - 1].e });
  } else if (name === "sugestao_fechar") fire("sugestao", null);
  else if (name === "work_pause") pauseAll();
  else if (name === "work_resume") {
    pauseAll();
    const e = entries.find((x) => x.id === args.id);
    if (e) {
      e.segs.push({ s: now, e: null });
      e.done = false;
    }
  } else if (name === "work_finish" || name === "work_stop") {
    const e = args.id != null ? entries.find((x) => x.id === args.id) : entries.find((x) => x.segs[x.segs.length - 1].e == null);
    if (e) {
      const l = e.segs[e.segs.length - 1];
      if (l.e == null) l.e = now;
      e.done = true;
    }
  } else if (name === "work_delete") entries = entries.filter((e) => e.id !== args.id);
  else if (name === "work_update") entries = entries.map((e) => (e.id === args.id ? ({ ...e, ...args } as Entry) : e));
  else if (name === "work_sent") {
    const ps = (args.periods as { id: number; s: number }[]) ?? [];
    entries = entries.map((e) => ({ ...e, segs: e.segs.map((g) => (ps.some((p) => p.id === e.id && p.s === g.s) || ((args.ids as number[]) ?? []).includes(e.id) ? { ...g, sent: true } : g)) }));
  } else if (name === "work_reopen") {
    const e = entries.find((x) => x.id === args.id);
    if (e) e.segs[e.segs.length - 1].e = null;
  }
  else if (name === "config_set") {
    config = args as unknown as Config;
    fire("config", config);
  } else if (name === "mixer" || name === "mixer_set") {
    if (name === "mixer_set") mixer = mixer.map((m) => (m.nome === args.nome ? { ...m, ...(args.volume != null ? { volume: Number(args.volume) } : {}), ...(args.mudo != null ? { mudo: Boolean(args.mudo) } : {}) } : m));
    return mixer.map((m) => ({ ...m, nivel: m.mudo ? 0 : Math.round(Math.random() * m.volume * 0.8) }));
  } else if (name === "visualizador") {
    if (!vizTimer)
      vizTimer = window.setInterval(() => {
        const t = Date.now();
        const kick = Math.max(0, Math.sin(t / 140)) ** 6;
        fire("viz", {
          b: Array.from({ length: 28 }, (_, i) => Math.max(0, Math.min(1, 0.72 - i * 0.017 + (i < 6 ? kick * 0.3 : 0) + Math.sin(t / 180 + i * 0.7) * 0.16 + Math.random() * 0.1))),
          w: Array.from({ length: 128 }, (_, i) => 0.3 * Math.sin(i / 6 + t / 90) + 0.15 * Math.sin(i / 2.3) + 0.05 * (Math.random() - 0.5)),
        });
      }, 33);
    return {};
  } else if (name === "lyrics") {
    if (new URLSearchParams(location.search).has("semletra")) return { sem: "lrclib: sem conexão (a rede pode estar bloqueando) · NetEase: não tem · Kugou: não tem · lyrics.ovh: respondeu 503" };
    return { synced: Array.from({ length: 12 }, (_, i) => `[00:${String(40 + i * 4).padStart(2, "0")}.00]Linha ${i + 1} da letra de exemplo`).join("\n") };
  }
  entries = entries.map(refresh);
  publish();
  return null;
}
