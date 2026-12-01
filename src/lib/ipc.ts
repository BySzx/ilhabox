import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export async function call<T = void>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri) throw new Error(`sem tauri: ${cmd}`);
  return invoke<T>(cmd, args);
}

export function quiet<T = void>(cmd: string, args?: Record<string, unknown>): Promise<T | undefined> {
  return call<T>(cmd, args).catch(() => undefined);
}

export function on<T>(event: string, fn: (payload: T) => void): void {
  if (isTauri) void listen<T>(event, (e) => fn(e.payload));
}

export { Channel };
