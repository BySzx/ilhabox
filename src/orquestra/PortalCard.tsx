import { createSignal, onCleanup, onMount, Show, type JSX } from "solid-js";
import { Channel, call, on } from "../lib/ipc";
import { contentRect } from "./portalgeom";
import { updateCard, type Card } from "./store";

type Dev = NonNullable<Card["device"]>;

export const PORTAL_DEVICES: { key: Dev; nome: string }[] = [
  { key: "desktop", nome: "Computador" },
  { key: "iphone", nome: "iPhone 15" },
  { key: "galaxy", nome: "Galaxy S24" },
  { key: "android", nome: "Android (de verdade)" },
];

const SPECIAL = new Set(["Enter", "Backspace", "Tab", "Escape", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Delete"]);

/** The live screen inside a portal card: the Edge browser (desktop / phone emulation) or the real Android. */
export function PortalBody(p: { card: Card }): JSX.Element {
  let img!: HTMLImageElement;
  let box!: HTMLDivElement;
  const [src, setSrc] = createSignal("");
  const [aberto, setAberto] = createSignal(false);
  const [carregando, setCarregando] = createSignal(false);
  const [aviso, setAviso] = createSignal("");
  const [erro, setErro] = createSignal("");
  const [url, setUrl] = createSignal(p.card.url ?? "");
  const device = (): Dev => p.card.device ?? "desktop";
  const android = () => device() === "android";

  const fechado = () => {
    setAberto(false);
    setSrc("");
    setAviso("");
  };

  const attach = async (navegar?: string) => {
    setCarregando(true);
    setErro("");
    try {
      const ch = new Channel<string>();
      if (android()) {
        ch.onmessage = (b64) => setSrc(`data:image/png;base64,${b64}`);
        setAviso("Ligando o Android… (a primeira vez leva 1 a 2 minutos)");
        await call("android_open", { id: p.card.id, url: navegar && navegar !== "about:blank" ? navegar : null, on: ch });
        setAberto(true);
        setAviso("");
        if (navegar && navegar !== "about:blank") updateCard(p.card.id, { url: navegar, running: true });
        else updateCard(p.card.id, { running: true });
        return;
      }
      ch.onmessage = (b64) => setSrc(`data:image/jpeg;base64,${b64}`);
      const r = await call<{ url: string; titulo: string }>("portal_open", { id: p.card.id, url: navegar ?? null, device: device(), on: ch });
      setAberto(true);
      if (r?.url && r.url !== "about:blank") {
        setUrl(r.url);
        updateCard(p.card.id, { url: r.url, running: true });
      }
    } catch (e) {
      setErro(String(e));
      fechado();
    } finally {
      setCarregando(false);
    }
  };

  const stop = (dev: Dev = device()) => {
    if (dev === "android") void call("android_close", { id: p.card.id }).catch(() => undefined);
    else void call("portal_close", { id: p.card.id }).catch(() => undefined);
    fechado();
    updateCard(p.card.id, { running: false });
  };

  onMount(async () => {
    const vivo = android()
      ? await call<boolean>("android_alive", { id: p.card.id }).catch(() => false)
      : await call<boolean>("portal_alive", { id: p.card.id }).catch(() => false);
    if (vivo) void attach();
    else if (p.card.running && (p.card.url || android())) void attach(p.card.url); // was open when the Ilha closed: comes back
    // an agent opened/closed this portal through the MCP tools
    on<{ card: string; aberto: boolean; url?: string; device?: string }>("portal-estado", (e) => {
      if (e.card !== p.card.id) return;
      if (e.device && e.device !== p.card.device) updateCard(p.card.id, { device: e.device as Dev });
      if (!e.aberto) {
        fechado();
        updateCard(p.card.id, { running: false });
        return;
      }
      if (e.url) setUrl(e.url);
      void attach();
    });
    on<{ card: string; texto: string }>("android-estado", (e) => {
      if (e.card === p.card.id && !aberto()) setAviso(e.texto);
    });
  });
  const detach = () => {
    if (android()) void call("android_detach").catch(() => undefined);
    else void call("portal_detach", { id: p.card.id }).catch(() => undefined);
  };
  onCleanup(detach);

  // The live screen costs CPU in the canvas (decoding frames): pause it while nobody can see it —
  // card scrolled off the canvas, or the Orquestra window minimized/hidden — and resume on return.
  let visivel = true;
  let pausado = false;
  const rever = () => {
    const ver = visivel && !document.hidden;
    if (!ver && aberto() && !pausado) {
      pausado = true;
      detach();
    } else if (ver && pausado) {
      pausado = false;
      if (aberto()) void attach();
    }
  };
  onMount(() => {
    const io = new IntersectionObserver((es) => {
      visivel = es.some((e) => e.isIntersecting);
      rever();
    });
    io.observe(box);
    document.addEventListener("visibilitychange", rever);
    onCleanup(() => {
      io.disconnect();
      document.removeEventListener("visibilitychange", rever);
    });
  });

  const nav = async (acao: "ir" | "voltar" | "recarregar", valor?: string) => {
    if (!aberto()) return attach(acao === "ir" ? valor : undefined);
    try {
      if (android()) {
        if (acao === "ir") {
          const r = await call<{ url?: string }>("android_nav", { acao: "ir", valor: valor ?? "" });
          if (r?.url) updateCard(p.card.id, { url: r.url });
        } else await call("android_nav", { acao: acao === "voltar" ? "voltar" : "inicio", valor: null });
        return;
      }
      const r = await call<{ url: string }>("portal_nav", { id: p.card.id, acao, valor: valor ?? null });
      if (r?.url) {
        setUrl(r.url);
        updateCard(p.card.id, { url: r.url });
      }
    } catch (e) {
      setErro(String(e));
    }
  };

  const trocar = async (novo: Dev) => {
    const antes = device();
    const estava = aberto();
    updateCard(p.card.id, { device: novo });
    // Edge and Android are different engines: switching between them stops one (frees the RAM)
    if ((antes === "android") !== (novo === "android")) {
      if (estava) stop(antes);
      return;
    }
    if (!estava || novo === "android") return;
    try {
      await call("portal_nav", { id: p.card.id, acao: "dispositivo", valor: novo });
      await attach(); // restart the stream at the new size
    } catch (e) {
      setErro(String(e));
    }
  };

  const point = (e: MouseEvent) => {
    const r = box.getBoundingClientRect();
    const c = contentRect(r.width, r.height, img.naturalWidth, img.naturalHeight);
    return { x: e.clientX - r.left - c.x, y: e.clientY - r.top - c.y, w: c.w, h: c.h };
  };

  const input = (tipo: string, extra: Record<string, unknown>) => {
    const base = { tipo, x: 0, y: 0, w: 1, h: 1, delta: null, texto: null, ...extra };
    const r = android() ? call("android_input", base) : call("portal_input", { id: p.card.id, ...base });
    void r.catch((e) => setErro(String(e)));
  };

  return (
    <div class="portal">
      <div class="portal-bar" onPointerDown={(e) => e.stopPropagation()}>
        <button class="portal-btn" title="Voltar" onClick={() => void nav("voltar")}>←</button>
        <button class="portal-btn" title={android() ? "Tela inicial do Android" : "Recarregar"} onClick={() => void nav("recarregar")}>{android() ? "⌂" : "↻"}</button>
        <input
          class="portal-url"
          value={url()}
          placeholder={android() ? "endereço para abrir no Chrome do Android" : "endereço (ex.: localhost:3000)"}
          onInput={(e) => setUrl(e.currentTarget.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") void nav("ir", url());
          }}
        />
        <select class="portal-dev" value={device()} onChange={(e) => void trocar(e.currentTarget.value as Dev)}>
          {PORTAL_DEVICES.map((d) => <option value={d.key}>{d.nome}</option>)}
        </select>
        <Show
          when={aberto()}
          fallback={<button class="portal-btn on" disabled={carregando()} onClick={() => void attach(url() || "about:blank")}>{carregando() ? (android() ? "Ligando…" : "Abrindo…") : android() ? "Ligar" : "Abrir"}</button>}
        >
          <button class="portal-btn stop" title={android() ? "Desliga o Android (libera a memória)" : "Parar: fecha o navegador deste portal"} onClick={() => stop()}>
            {android() ? "Desligar" : "Parar"}
          </button>
        </Show>
      </div>
      <div
        class="portal-screen"
        classList={{ phone: device() !== "desktop" }}
        ref={box}
        tabIndex={0}
        onPointerDown={(e) => {
          e.stopPropagation();
          box.focus();
        }}
        onClick={(e) => {
          if (!aberto() || !img.naturalWidth) return;
          const q = point(e);
          if (q.x < 0 || q.y < 0 || q.x > q.w || q.y > q.h) return;
          input("clique", q);
        }}
        onWheel={(e) => {
          if (!aberto()) return;
          e.stopPropagation();
          e.preventDefault();
          input("roda", { ...point(e), delta: e.deltaY });
        }}
        onKeyDown={(e) => {
          if (!aberto() || e.ctrlKey || e.metaKey || e.altKey) return;
          e.stopPropagation();
          if (SPECIAL.has(e.key)) {
            e.preventDefault();
            input("tecla", { texto: e.key });
          } else if (e.key.length === 1) {
            e.preventDefault();
            input("texto", { texto: e.key });
          }
        }}
      >
        <Show
          when={src()}
          fallback={
            <div class="portal-empty dim">
              {aviso() ||
                (carregando()
                  ? "Abrindo o navegador…"
                  : aberto()
                    ? "Carregando…"
                    : android()
                      ? "Android desligado. Clique em Ligar (usa uns 2 GB de RAM enquanto estiver ligado)."
                      : "Portal fechado. Digite um endereço e clique em Abrir.")}
            </div>
          }
        >
          <img ref={img} src={src()} alt="" draggable={false} />
        </Show>
      </div>
      <Show when={erro()}>
        <div class="portal-err">{erro()}</div>
      </Show>
    </div>
  );
}
