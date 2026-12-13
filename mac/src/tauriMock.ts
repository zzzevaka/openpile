// Test double for the Tauri IPC: commands answer from a handler map, events are fired by hand.
import { vi } from "vitest";
import { setLang } from "./i18n";

export const calls: { cmd: string; args: unknown }[] = [];
export const handlers: Record<string, (args: any) => unknown> = {};
const listeners: Record<string, ((e: { payload: unknown }) => void)[]> = {};

export function emit(event: string, payload: unknown = null) {
  (listeners[event] ?? []).forEach((f) => f({ payload }));
}

export function resetMock() {
  setLang("ru");
  calls.length = 0;
  for (const k of Object.keys(handlers)) delete handlers[k];
  for (const k of Object.keys(listeners)) delete listeners[k];
}

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    const h = handlers[cmd];
    return h ? h(args) : undefined;
  }),
  convertFileSrc: (p: string) => `asset://localhost${p}`,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (event: string, cb: (e: { payload: unknown }) => void) => {
    (listeners[event] ??= []).push(cb);
    return () => {
      listeners[event] = (listeners[event] ?? []).filter((f) => f !== cb);
    };
  }),
}));
