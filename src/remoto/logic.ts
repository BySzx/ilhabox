export type Fase = "trabalhando" | "esperando" | "pronto" | "terminal" | "parado" | "encerrado";

export type Cartao = {
  id: string;
  nome: string;
  tipo: string;
  papel?: string | null;
  fase: Fase;
  detalhe: string;
  desde?: number | null;
  fila: number;
  vivo: boolean;
};

export type Fora = { sessao: string; projeto: string; fase: "trabalhando" | "esperando" | "pronto"; detalhe: string; desde: number };

export type Estado = { pc: string; app: string; versao: string; orquestra: boolean; cartoes: Cartao[]; fora: Fora[] };

export type Aviso = { tipo: "esperando" | "terminou"; quem: string; texto: string; sessao: string; cartao: string; ts: number };

export const FASE_NOME: Record<Fase, string> = {
  esperando: "Esperando você",
  trabalhando: "Trabalhando",
  pronto: "Pronto",
  terminal: "Terminal",
  parado: "Parado",
  encerrado: "Encerrado",
};

const RANK: Record<Fase, number> = { esperando: 0, trabalhando: 1, pronto: 2, terminal: 3, parado: 4, encerrado: 5 };

export function papelNome(p?: string | null): string {
  return p === "maestro" ? "Maestro" : p === "trabalhador" ? "Trabalhador" : p === "testador" ? "Testador" : "";
}

/** Who needs the user first, then who is busy; the Maestro leads its group. */
export function ordenar(l: Cartao[]): Cartao[] {
  return l
    .map((c, i) => ({ c, i }))
    .sort((a, b) => RANK[a.c.fase] - RANK[b.c.fase] || Number(b.c.papel === "maestro") - Number(a.c.papel === "maestro") || a.i - b.i)
    .map((x) => x.c);
}

export function desde(t: number | null | undefined, agora: number): string {
  if (!t) return "";
  const m = Math.floor((agora - t) / 60000);
  if (m < 1) return "agora";
  if (m < 60) return `há ${m} min`;
  const h = Math.floor(m / 60);
  return h < 24 ? `há ${h} h${m % 60 ? ` ${m % 60} min` : ""}` : `há ${Math.floor(h / 24)} d`;
}

/** Font size that fits `cols` monospace columns in `width` px (never unreadably small). */
export function fonteQueCabe(width: number, cols: number, min = 7, max = 15): number {
  if (width <= 0 || cols <= 0) return min;
  return Math.max(min, Math.min(max, Math.floor((width / (cols * 0.6)) * 10) / 10));
}

/** Terminal rows into readable text: wrapped rows joined, trailing spaces cut, blank runs collapsed. */
export function textoDaTela(linhas: { texto: string; continua: boolean }[]): string {
  const out: string[] = [];
  for (const l of linhas) {
    if (l.continua && out.length) out[out.length - 1] += l.texto;
    else out.push(l.texto);
  }
  const limpo: string[] = [];
  for (const raw of out) {
    let l = raw.replace(/\s+$/, "").replace(/\s{2,}[│┃|]$/, "");
    if (/^[\s╭╮╰╯─━═┌┐└┘├┤┬┴┼│┃]+$/.test(l) && l.length > 12) l = "────────────";
    if (!l && !limpo[limpo.length - 1]) continue;
    limpo.push(l);
  }
  while (limpo.length && !limpo[limpo.length - 1]) limpo.pop();
  return limpo.join("\n");
}

/** Keys the phone can press in a terminal. */
export const TECLAS: { nome: string; dados: string }[] = [
  { nome: "Enter", dados: "\r" },
  { nome: "Esc", dados: "\x1b" },
  { nome: "↑", dados: "\x1b[A" },
  { nome: "↓", dados: "\x1b[B" },
  { nome: "←", dados: "\x1b[D" },
  { nome: "→", dados: "\x1b[C" },
  { nome: "Tab", dados: "\t" },
  { nome: "⇧Tab", dados: "\x1b[Z" },
  { nome: "Ctrl+C", dados: "\x03" },
  { nome: "1", dados: "1" },
  { nome: "2", dados: "2" },
  { nome: "3", dados: "3" },
];
