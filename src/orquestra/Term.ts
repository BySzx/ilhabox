import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { Channel, call } from "../lib/ipc";
import type { Card } from "./store";

type Msg = { t: "data"; b64: string } | { t: "exit"; code: number };

const dec = (b64: string): Uint8Array => Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));

export type TermState = "rodando" | "parado" | "encerrado" | "erro";

/** One xterm.js bound to one Rust pseudo-terminal (by card id). */
export class TermHandle {
  readonly term: Terminal;
  private fit = new FitAddon();
  private ro?: ResizeObserver;
  private resizeT = 0;

  constructor(private card: Card, private onState: (s: TermState, info?: string) => void) {
    this.term = new Terminal({
      fontFamily: '"Cascadia Mono", "JetBrains Mono Variable", Consolas, monospace',
      fontSize: 13,
      cursorBlink: true,
      allowProposedApi: false,
      scrollback: 5000,
      theme: { background: "#0e0e12", foreground: "#e8e8ec", cursor: "#D97757", selectionBackground: "#D9775755" },
    });
    this.term.loadAddon(this.fit);
    this.term.onData((d) => void call("pty_write", { id: this.card.id, data: d }).catch(() => undefined));
    // Windows shortcuts: Ctrl+V / Shift+Insert paste (xterm would send ^V), Ctrl+C copies when there is a selection.
    this.term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown") return true;
      const k = e.key.toLowerCase();
      if ((e.ctrlKey && !e.altKey && k === "v") || (e.shiftKey && e.key === "Insert")) return false;
      if (e.ctrlKey && !e.altKey && (k === "c" || k === "insert") && this.term.hasSelection()) {
        void navigator.clipboard.writeText(this.term.getSelection()).catch(() => undefined);
        this.term.clearSelection();
        return false;
      }
      return true;
    });
  }

  private send(data: string): void {
    void call("pty_write", { id: this.card.id, data }).catch(() => undefined);
  }

  mount(el: HTMLElement): void {
    this.term.open(el);
    // A picture on the clipboard (a print) has no text: hand Claude Code its own ^V, which reads the image.
    el.addEventListener(
      "paste",
      (e) => {
        const cd = e.clipboardData;
        if (!cd || cd.getData("text/plain")) return;
        if ([...cd.items].some((i) => i.type.startsWith("image/"))) {
          e.preventDefault();
          e.stopImmediatePropagation();
          this.send("\x16");
        }
      },
      true,
    );
    // Right click: copy the selection, or paste when nothing is selected (like Windows Terminal).
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      if (this.term.hasSelection()) {
        void navigator.clipboard.writeText(this.term.getSelection()).catch(() => undefined);
        this.term.clearSelection();
      } else {
        void navigator.clipboard
          .readText()
          .then((t) => (t ? this.term.paste(t) : this.send("\x16")))
          .catch(() => this.send("\x16"));
      }
    });
    this.fitNow();
    this.ro = new ResizeObserver(() => {
      clearTimeout(this.resizeT);
      this.resizeT = window.setTimeout(() => this.fitNow(), 80);
    });
    this.ro.observe(el);
  }

  private fitNow(): void {
    try {
      this.fit.fit();
    } catch {
      return;
    }
    void call("pty_resize", { id: this.card.id, cols: this.term.cols, rows: this.term.rows }).catch(() => undefined);
  }

  /** Live output arriving while the buffer snapshot is being applied waits here (no loss, no repeat). */
  private held: Msg[] | null = null;

  private apply(m: Msg): void {
    if (m.t === "data") this.term.write(dec(m.b64));
    else {
      this.term.write(`\r\n\x1b[2m[processo encerrado, código ${m.code}]\x1b[0m\r\n`);
      this.onState("encerrado");
    }
  }

  private channel(): Channel<Msg> {
    const ch = new Channel<Msg>();
    ch.onmessage = (m) => (this.held ? this.held.push(m) : this.apply(m));
    return ch;
  }

  /**
   * Reconnects to the card's terminal. Live: shows the recent output then streams on (returns true).
   * Ended while the window was closed: shows its last output and the exit code (returns true, state "encerrado").
   */
  async attach(): Promise<boolean> {
    const alive = await call<boolean>("pty_alive", { id: this.card.id }).catch(() => false);
    const code = alive ? null : await call<number | null>("pty_exit_code", { id: this.card.id }).catch(() => null);
    if (!alive && code === null) return false;
    this.held = [];
    this.term.reset();
    const buf = await call<string>("pty_attach", { id: this.card.id, on: this.channel() }).catch(() => null);
    const queued = this.held;
    this.held = null;
    if (buf === null) return false;
    this.term.write(dec(buf));
    for (const m of queued) this.apply(m);
    if (alive) this.onState("rodando");
    else this.apply({ t: "exit", code: code ?? -1 });
    return true;
  }

  /** Starts the card's process (new session, or `resume` an existing Claude session). */
  async start(resume: boolean): Promise<void> {
    this.term.reset();
    try {
      await call("pty_spawn", {
        id: this.card.id, kind: this.card.kind, cwd: this.card.cwd, cols: this.term.cols, rows: this.term.rows,
        session: this.card.session ?? null, resume, name: this.card.name, role: this.card.role,
        model: this.card.model || null, effort: this.card.effort || null, allow: this.card.allow ?? null, mode: this.card.mode ?? null, on: this.channel(),
      });
      this.onState("rodando");
      this.term.focus();
    } catch (e) {
      this.term.write(`\x1b[31m${String(e)}\x1b[0m\r\n`);
      this.onState("erro", String(e));
    }
  }

  focus(): void {
    this.term.focus();
  }

  dispose(): void {
    this.ro?.disconnect();
    this.term.dispose();
  }
}
