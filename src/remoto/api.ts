// The page is served by the PC itself (remoto.rs). The phone app opens it as `/#t=<token>&c=<card>`:
// the token never travels in a request line except for the event streams, which can't set headers.

type Ponte = { voltar?: () => void; pcNome?: () => string };

const hash = new URLSearchParams(location.hash.slice(1));
const guardado = (() => {
  try {
    return sessionStorage.getItem("t") ?? "";
  } catch {
    return "";
  }
})();

export const token = hash.get("t") ?? guardado;
export const cartaoInicial = hash.get("c") ?? "";
export const ponte: Ponte | undefined = (window as unknown as { OrqRemoto?: Ponte }).OrqRemoto;

try {
  if (hash.get("t")) sessionStorage.setItem("t", token);
} catch {
  /* sem armazenamento: o token fica só nesta página */
}
if (location.hash) history.replaceState(null, "", location.pathname);

export async function enviar<T = unknown>(rota: string, corpo: Record<string, unknown> = {}): Promise<T> {
  const r = await fetch(rota, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
    body: JSON.stringify(corpo),
  });
  const j = (await r.json().catch(() => ({ ok: false, erro: `O PC respondeu ${r.status}` }))) as { ok: boolean; data?: T; erro?: string };
  if (!j.ok) throw new Error(j.erro ?? "Não deu certo.");
  return j.data as T;
}

export function fluxo(rota: string): EventSource {
  return new EventSource(`${rota}${rota.includes("?") ? "&" : "?"}t=${encodeURIComponent(token)}`);
}

export const tecla = (id: string, dados: string) => enviar("/remoto/tecla", { id, dados });
export const mensagem = (id: string, texto: string) => enviar("/remoto/mensagem", { id, texto });
export const abrirOrquestra = () => enviar("/remoto/abrir");

export async function buscar<T = unknown>(rota: string): Promise<T> {
  const r = await fetch(rota, { headers: { Authorization: `Bearer ${token}` }, cache: "no-store" });
  if (!r.ok) throw new Error(`O PC respondeu ${r.status}`);
  return (await r.json()) as T;
}
