import { createStore } from "solid-js/store";

/** Messages waiting to be typed into each card (Rust `orq-fila` event), by card id. */
export const [fila, setFilaStore] = createStore<Record<string, number>>({});

export function setFila(card: string, n: number): void {
  setFilaStore(card, Math.max(0, Math.floor(n)));
}

/** Text for the card chip, or "" when nothing is waiting. */
export function filaLabel(n: number | undefined): string {
  if (!n) return "";
  return n === 1 ? "✉ 1 na fila" : `✉ ${n} na fila`;
}
