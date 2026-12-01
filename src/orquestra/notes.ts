import type { Card, Link } from "./store";

export const NOTE_W = 300;
export const NOTE_H = 170;

/** Sticky note written by an agent: placed under its card (stacked), linked to it. */
export function noteFromEvent(cards: Card[], from: string, text: string, id: string): { card: Card; link: Link } | null {
  const src = cards.find((c) => c.id === from);
  if (!src) return null;
  let y = src.y + src.h + 30;
  const mine = cards.filter((c) => c.kind === "nota" && c.x === src.x && c.y >= src.y + src.h);
  for (const n of mine) y = Math.max(y, n.y + n.h + 16);
  return {
    card: { id, name: `Nota de ${src.name}`, kind: "nota", cwd: "", role: "trabalhador", text, x: src.x, y, w: NOTE_W, h: NOTE_H },
    link: { a: from, b: id },
  };
}
