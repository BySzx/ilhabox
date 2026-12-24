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

export type Humor = "parado" | "pensando" | "lendo" | "escrevendo" | "rodando" | "testando" | "esperando" | "feliz" | "dormindo" | "ajudante";

export type TipoPasso = "ler" | "editar" | "rodar" | "testar" | "web" | "agente" | "outro";
export type Item =
  | { t: "voce"; texto: string; ts: string }
  | { t: "claude"; texto: string; ts: string }
  | { t: "passo"; tipo: TipoPasso; verbo: string; alvo: string; ts: string };
export type Grupo = Item | { t: "grupo"; tipo: TipoPasso; verbo: string; passos: Extract<Item, { t: "passo" }>[]; ts: string };

const GERUNDIO: Record<TipoPasso, string> = { ler: "Lendo", editar: "Escrevendo", rodar: "Rodando um comando", testar: "Testando", web: "Pesquisando", agente: "Chamando um ajudante", outro: "Trabalhando" };
const HUMOR_DO_PASSO: Record<TipoPasso, Humor> = { ler: "lendo", editar: "escrevendo", rodar: "rodando", testar: "testando", web: "lendo", agente: "ajudante", outro: "pensando" };

/** Clawd's scene for a card in a list (state only). */
export function humorDaFase(f: Fase): Humor {
  return f === "esperando" ? "esperando" : f === "trabalhando" ? "pensando" : f === "pronto" ? "feliz" : f === "terminal" ? "parado" : "dormindo";
}

/** Clawd's scene and caption at the end of the conversation: what it is doing right now. */
export function agora(f: Fase, itens: Item[]): { humor: Humor; texto: string } {
  if (f === "esperando") return { humor: "esperando", texto: "Esperando você" };
  if (f === "pronto") return { humor: "feliz", texto: "Pronto" };
  if (f === "parado" || f === "encerrado") return { humor: "dormindo", texto: f === "parado" ? "Parado" : "Encerrado" };
  if (f === "terminal") return { humor: "parado", texto: "Terminal" };
  const u = itens[itens.length - 1];
  if (u?.t === "passo") return { humor: HUMOR_DO_PASSO[u.tipo], texto: GERUNDIO[u.tipo] };
  return { humor: "pensando", texto: "Pensando…" };
}

const INFINITIVO: Record<string, string> = { Leu: "ler", Editou: "editar", Criou: "criar", Rodou: "rodar", Testou: "rodar", Buscou: "buscar", Procurou: "procurar", Abriu: "abrir", Pesquisou: "pesquisar", Usou: "usar" };

/** What a waiting agent asks permission for: its last step. */
export function pedido(itens: Item[]): string {
  const u = itens[itens.length - 1];
  if (u?.t !== "passo") return "";
  const v = INFINITIVO[u.verbo];
  return v ? `Quer ${v}${u.alvo ? `: ${u.alvo}` : ""}` : `${u.verbo}${u.alvo ? `: ${u.alvo}` : ""}`;
}

const PLURAL: Record<string, string> = {
  Leu: "arquivos", Editou: "arquivos", Criou: "arquivos", Rodou: "comandos", Testou: "testes", Buscou: "buscas", Procurou: "buscas",
  Abriu: "páginas", Pesquisou: "pesquisas", Usou: "ferramentas",
};

export function nomeDoGrupo(verbo: string, n: number): string {
  return `${verbo} ${n} ${PLURAL[verbo] ?? "vezes"}`;
}

/** Three or more steps of the same kind in a row become one line ("Leu 12 arquivos"). */
export function agrupar(itens: Item[]): Grupo[] {
  const out: Grupo[] = [];
  let i = 0;
  while (i < itens.length) {
    const a = itens[i];
    if (a.t !== "passo") {
      out.push(a);
      i++;
      continue;
    }
    let j = i;
    while (j < itens.length && itens[j].t === "passo" && (itens[j] as typeof a).verbo === a.verbo) j++;
    const run = itens.slice(i, j) as Extract<Item, { t: "passo" }>[];
    if (run.length >= 3) out.push({ t: "grupo", tipo: a.tipo, verbo: a.verbo, passos: run, ts: a.ts });
    else out.push(...run);
    i = j;
  }
  return out;
}

export function hora(ts: string): string {
  const d = new Date(ts);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
}

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function inline(s: string): string {
  return esc(s)
    .replace(/`([^`\n]+)`/g, "<code>$1</code>")
    .replace(/\*\*([^*\n]+)\*\*/g, "<b>$1</b>");
}

/** The little Markdown Claude writes (titles, lists, bold, code), as safe HTML. */
export function md(texto: string): string {
  const out: string[] = [];
  const partes = texto.split(/```[^\n]*\n?/);
  partes.forEach((parte, k) => {
    if (k % 2 === 1) {
      out.push(`<pre>${esc(parte.replace(/\n$/, ""))}</pre>`);
      return;
    }
    let lista: "ul" | "ol" | null = null;
    let par: string[] = [];
    const fecharPar = () => {
      if (par.length) out.push(`<p>${par.join("<br>")}</p>`);
      par = [];
    };
    const fecharLista = () => {
      if (lista) out.push(`</${lista}>`);
      lista = null;
    };
    for (const linha of parte.split("\n")) {
      const t = linha.trim();
      const h = /^#{1,4}\s+(.*)$/.exec(t);
      const ul = /^[-*•]\s+(.*)$/.exec(t);
      const ol = /^\d+[.)]\s+(.*)$/.exec(t);
      if (!t) {
        fecharPar();
        fecharLista();
      } else if (h) {
        fecharPar();
        fecharLista();
        out.push(`<h4>${inline(h[1])}</h4>`);
      } else if (ul || ol) {
        fecharPar();
        const tipo = ul ? "ul" : "ol";
        if (lista !== tipo) {
          fecharLista();
          out.push(`<${tipo}>`);
          lista = tipo;
        }
        out.push(`<li>${inline((ul ?? ol)![1])}</li>`);
      } else {
        fecharLista();
        par.push(inline(t));
      }
    }
    fecharPar();
    fecharLista();
  });
  return out.join("");
}
