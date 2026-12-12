// @vitest-environment jsdom
import "./tauriMock";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Item, Status } from "./api";
import { calls, emit, handlers, resetMock } from "./tauriMock";
import { Inbox } from "./Inbox";

// jsdom has no layout.
Element.prototype.scrollIntoView = () => {};

const status: Status = {
  runtimes: [],
  pending: 0,
  recording_secs: null,
  screen_permission: true,
  idle_minutes: 10,
  data_dir: "/data",
};

const mk = (id: string, over: Partial<Item> = {}): Item => ({
  id,
  kind: "text",
  created_at: Date.now(),
  updated_at: Date.now(),
  archived: false,
  title: `Заметка ${id}`,
  title_source: "ai",
  description: `Описание ${id}`,
  description_source: "ai",
  content_text: `текст ${id}`,
  attachment_path: null,
  transcript: null,
  image_text: null,
  tags: [],
  suggested_tags: [],
  job_status: "completed",
  job_error: null,
  model: "Qwen",
  processing_ms: 2000,
  ...over,
});

let items: Item[];

beforeEach(() => {
  resetMock();
  items = [mk("a", { suggested_tags: ["покупки"] }), mk("b"), mk("c", { job_status: "failed", job_error: "timeout" })];
  handlers.list_items = () => items;
  handlers.list_tags = () => [{ id: "t1", name: "работа", count: 2 }];
  handlers.status = () => status;
});
afterEach(cleanup);

const cmds = (name: string) => calls.filter((c) => c.cmd === name).map((c) => c.args);

describe("Inbox", () => {
  it("lists items, shows the first card and failed status", async () => {
    render(<Inbox />);
    await screen.findAllByText("Заметка a");
    expect(screen.getByText("Не удалось обработать: timeout")).toBeTruthy();
    expect((screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value).toBe("Заметка a");
    expect(screen.getByText("3 записи")).toBeTruthy();
  });

  it("keyboard triage: arrows move, E archives, Cmd+Backspace deletes", async () => {
    render(<Inbox />);
    await screen.findAllByText("Заметка a");
    fireEvent.keyDown(window, { key: "ArrowDown", code: "ArrowDown" });
    await waitFor(() => expect((screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value).toBe("Заметка b"));
    // Russian layout: E key produces "у"; shortcuts go by the physical key.
    fireEvent.keyDown(window, { key: "у", code: "KeyE" });
    fireEvent.keyDown(window, { key: "Backspace", code: "Backspace", metaKey: true });
    await waitFor(() => {
      expect(cmds("set_archived")).toEqual([{ id: "b", archived: true }]);
      expect(cmds("delete_item")).toHaveLength(1);
    });
  });

  it("search and tag filter are sent to the backend", async () => {
    render(<Inbox />);
    await screen.findAllByText("Заметка a");
    fireEvent.change(screen.getByPlaceholderText(/Поиск/), { target: { value: "банк" } });
    fireEvent.click(screen.getByText("# работа"));
    await waitFor(() =>
      expect(cmds("list_items")).toContainEqual({ query: { archived: false, query: "банк", tag_id: "t1" } }),
    );
  });

  it("adds a suggested tag in one click", async () => {
    render(<Inbox />);
    fireEvent.click(await screen.findByText(/\+ покупки/));
    await waitFor(() => expect(cmds("add_tag")).toEqual([{ id: "a", name: "покупки" }]));
  });

  it("does not overwrite a title being edited when the AI result arrives", async () => {
    items = [mk("a", { title: "Заметка", title_source: "placeholder", job_status: "running" })];
    render(<Inbox />);
    const title = (await screen.findByLabelText("Заголовок")) as HTMLTextAreaElement;
    fireEvent.focus(title);
    fireEvent.change(title, { target: { value: "Мой заголовок" } });
    items = [mk("a", { title: "AI заголовок" })];
    await act(async () => emit("items-changed", "a"));
    await waitFor(() => expect(screen.getAllByText("AI заголовок").length).toBeGreaterThan(0));
    expect(title.value).toBe("Мой заголовок");
    fireEvent.blur(title);
    await waitFor(() => expect(cmds("set_field")).toEqual([{ id: "a", field: "title", value: "Мой заголовок" }]));
  });

  it("shows the permission banner when capture is denied", async () => {
    render(<Inbox />);
    await screen.findAllByText("Заметка a");
    await act(async () => emit("permission-needed", "screen"));
    fireEvent.click(screen.getByText("Открыть настройки"));
    await waitFor(() => expect(cmds("open_permission_settings")).toEqual([{ pane: "screen" }]));
  });

  it("no microphone: banner without a settings button", async () => {
    render(<Inbox />);
    await screen.findAllByText("Заметка a");
    await act(async () => emit("permission-needed", "no-input"));
    expect(screen.getByText(/Не найден микрофон/)).toBeTruthy();
    expect(screen.queryByText("Открыть настройки")).toBeNull();
  });

  it("a slow older search response does not overwrite a newer one", async () => {
    let release: (v: Item[]) => void = () => {};
    handlers.list_items = (args: { query: { query?: string } }) =>
      args.query.query === "ба" ? new Promise<Item[]>((r) => (release = r)) : args.query.query === "банк" ? [mk("z")] : items;
    render(<Inbox />);
    await screen.findAllByText("Заметка a");
    const search = screen.getByPlaceholderText(/Поиск/);
    fireEvent.change(search, { target: { value: "ба" } });
    fireEvent.change(search, { target: { value: "банк" } });
    await screen.findAllByText("Заметка z");
    await act(async () => release([mk("old")]));
    expect(screen.queryByText("Заметка old")).toBeNull();
    expect(screen.getAllByText("Заметка z").length).toBeGreaterThan(0);
  });
});
