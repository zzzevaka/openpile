// @vitest-environment jsdom
import "./tauriMock";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { calls, handlers, resetMock } from "./tauriMock";
import { QuickAdd } from "./QuickAdd";

beforeEach(resetMock);
afterEach(cleanup);

const flush = () => new Promise((r) => setTimeout(r, 0));

describe("QuickAdd", () => {
  it("saves on Enter with parsed tags and clears the form", async () => {
    render(<QuickAdd />);
    const text = screen.getByPlaceholderText("Что запомнить?") as HTMLTextAreaElement;
    const tags = screen.getByPlaceholderText("#теги через пробел") as HTMLInputElement;
    fireEvent.change(text, { target: { value: "купить молоко" } });
    fireEvent.change(tags, { target: { value: "#дом, работа  #" } });
    fireEvent.keyDown(text, { key: "Enter" });
    await flush();
    expect(calls).toContainEqual({ cmd: "quick_add", args: { text: "купить молоко", tags: ["дом", "работа"] } });
    expect(text.value).toBe("");
    expect(tags.value).toBe("");
  });

  it("Shift+Enter does not save, empty text does not save", async () => {
    render(<QuickAdd />);
    const text = screen.getByPlaceholderText("Что запомнить?");
    fireEvent.keyDown(text, { key: "Enter" });
    fireEvent.change(text, { target: { value: "строка" } });
    fireEvent.keyDown(text, { key: "Enter", shiftKey: true });
    await flush();
    expect(calls.filter((c) => c.cmd === "quick_add")).toHaveLength(0);
  });

  it("Esc hides the window", async () => {
    render(<QuickAdd />);
    fireEvent.keyDown(screen.getByPlaceholderText("Что запомнить?"), { key: "Escape" });
    await flush();
    expect(calls.map((c) => c.cmd)).toContain("hide_quick_add");
  });

  it("a second Enter while saving does not create a duplicate", async () => {
    let done: () => void = () => {};
    handlers.quick_add = () => new Promise<void>((r) => (done = r));
    render(<QuickAdd />);
    const text = screen.getByPlaceholderText("Что запомнить?");
    fireEvent.change(text, { target: { value: "раз" } });
    fireEvent.keyDown(text, { key: "Enter" });
    fireEvent.keyDown(text, { key: "Enter" });
    done();
    await flush();
    expect(calls.filter((c) => c.cmd === "quick_add")).toHaveLength(1);
  });
});

