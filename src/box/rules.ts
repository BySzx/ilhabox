import { createSignal } from "solid-js";

/** Automatic page changes: what triggers each one and where it goes. */
export const RULES = [
  { id: "musica", label: "Música começou", page: "musica" },
  { id: "whats", label: "Mensagem no WhatsApp", page: "whats" },
  { id: "reuniao", label: "Em chamada (microfone)", page: "automacao" },
  { id: "ticket", label: "Ticket aberto no Movidesk", page: "tickets" },
  { id: "noite", label: "Fim do expediente", page: "ambiente" },
] as const;
export type RuleId = (typeof RULES)[number]["id"];

// Counts from when the panel opened, so it never jumps pages right at the start.
let lastActive = Date.now();
/** Someone is using the panel (finger or PC mouse): no automatic page change for a while. */
export const markActive = (): void => void (lastActive = Date.now());
export const idleFor = (): number => Date.now() - lastActive;

export const [switching, setSwitching] = createSignal<{ label: string; page: string; until: number } | null>(null);
