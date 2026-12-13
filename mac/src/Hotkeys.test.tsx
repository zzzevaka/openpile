// @vitest-environment jsdom
import "./tauriMock";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { Hotkey } from "./api";
import { hotkeyLabel, hotkeyList, HotkeySettings, pressedKeys, withHotkey } from "./Hotkeys";
import { calls, emit, handlers, resetMock } from "./tauriMock";

const key = (action: Hotkey["action"], keys: string | null, def = keys ?? "F1"): Hotkey => ({ action, keys, default: def });
let hotkeys: Hotkey[];

beforeEach(() => {
  resetMock();
  hotkeys = [key("stack", "control+alt+Space"), key("note", "control+alt+KeyT"), key("voice", null, "control+alt+KeyR")];
  handlers.list_hotkeys = () => hotkeys;
});
afterEach(cleanup);

const args = (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args);
const press = (el: Element, code: string, mods = {}) => fireEvent.keyDown(el, { code, key: code, ...mods });

it("names combinations and reads key presses", () => {
  expect(hotkeyLabel("control+alt+KeyT")).toBe("Ctrl+Option+T");
  expect(hotkeyLabel("shift+super+Digit4")).toBe("Shift+Cmd+4");
  expect(withHotkey("Текст", hotkeys, "note")).toBe("Текст · Ctrl+Option+T");
  expect(withHotkey("Голос", hotkeys, "voice")).toBe("Голос");
  expect(hotkeyList(hotkeys)).toBe("Ctrl+Option+T: заметка");
  const e = { code: "KeyN", ctrlKey: false, altKey: true, shiftKey: true, metaKey: false };
  expect(pressedKeys(e)).toBe("alt+shift+KeyN");
  expect(pressedKeys({ ...e, code: "AltLeft" })).toBeNull();
});

describe("HotkeySettings", () => {
  it("records a combination with the others switched off", async () => {
    render(<HotkeySettings />);
    const button = await screen.findByText("Ctrl+Option+T");
    fireEvent.click(button);
    expect(args("listen_hotkeys")).toEqual([{ on: false }]);
    press(button, "AltLeft", { altKey: true });
    expect(args("set_hotkey")).toEqual([]);
    press(button, "KeyN", { altKey: true, shiftKey: true });
    await waitFor(() => expect(args("set_hotkey")).toEqual([{ action: "note", keys: "alt+shift+KeyN" }]));
    await waitFor(() => expect(args("listen_hotkeys").at(-1)).toEqual({ on: true }));
    hotkeys = [key("note", "alt+shift+KeyN")];
    await act(async () => emit("hotkeys-changed"));
    expect(screen.getByText("Option+Shift+N")).toBeTruthy();
  });

  it("Esc cancels, Backspace turns off, a refusal is explained", async () => {
    render(<HotkeySettings />);
    const button = await screen.findByText("Ctrl+Option+T");
    fireEvent.click(button);
    press(button, "Escape");
    expect(screen.queryByText("Нажмите новое сочетание…")).toBeNull();
    fireEvent.click(button);
    press(button, "Backspace");
    await waitFor(() => expect(args("set_hotkey")).toEqual([{ action: "note", keys: null }]));
    handlers.set_hotkey = () => Promise.reject("hotkey_taken");
    fireEvent.click(button);
    press(button, "Space", { ctrlKey: true, altKey: true });
    await screen.findByText("Это сочетание уже занято другим действием.");
  });

  it("offers the defaults only when something differs; leaving restores the hotkeys", async () => {
    const { unmount } = render(<HotkeySettings />);
    fireEvent.click(await screen.findByText("Вернуть по умолчанию"));
    expect(args("reset_hotkeys")).toHaveLength(1);
    fireEvent.click(screen.getByText("Ctrl+Option+T"));
    unmount();
    expect(args("listen_hotkeys").at(-1)).toEqual({ on: true });
  });
});
