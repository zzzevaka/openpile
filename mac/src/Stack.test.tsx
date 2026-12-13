// @vitest-environment jsdom
import "./tauriMock";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Item, Profiles, Status } from "./api";
import { calls, emit, handlers, resetMock } from "./tauriMock";
import { setLang } from "./i18n";
import { rows } from "./Attachments";
import { Stack } from "./Stack";

const status: Status = {
  runtimes: [],
  pending: 0,
  recording_secs: null,
  screen_permission: true,
  data_dir: "/data",
  process_notes: true,
  process_screenshots: true,
  process_audio: true,
};

const mk = (id: string, over: Partial<Item> = {}): Item => ({
  id,
  created_at: Date.now(),
  updated_at: Date.now(),
  title: `Заметка ${id}`,
  title_source: "ai",
  text: `Описание ${id}`,
  text_source: "ai",
  preview: `Описание ${id}`,
  attachments: [],
  archived: false,
  tags: [],
  suggested_tags: [],
  job_status: "completed",
  job_error: null,
  reminder: null,
  ...over,
});

let items: Item[];
let profiles: Profiles;

beforeEach(() => {
  resetMock();
  items = [mk("a", { suggested_tags: ["покупки"] }), mk("b"), mk("c", { job_status: "failed", job_error: "timeout" })];
  handlers.list_items = () => items;
  handlers.list_tags = () => [{ id: "t1", name: "работа", count: 2 }];
  handlers.status = () => status;
  profiles = { active: "p1", profiles: [{ id: "p1", name: "Личный", count: 3 }, { id: "p2", name: "Рабочий", count: 0 }] };
  handlers.list_profiles = () => profiles;
});
afterEach(cleanup);

const cmds = (name: string) => calls.filter((c) => c.cmd === name).map((c) => c.args);

describe("Stack", () => {
  it("lists items, shows the first card and failed status", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    expect(screen.getByText("Не удалось обработать: timeout")).toBeTruthy();
    expect((screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value).toBe("Заметка a");
  });

  it("minimal header; settings open from the menu and close with Esc", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    expect(screen.queryByText("Скриншот")).toBeNull();
    fireEvent.click(screen.getByLabelText("Текст"));
    fireEvent.click(screen.getByLabelText("Скриншот"));
    fireEvent.click(screen.getByLabelText("Запись"));
    await waitFor(() => {
      expect(cmds("show_quick_add")).toHaveLength(1);
      expect(cmds("capture_screenshot")).toHaveLength(1);
      expect(cmds("toggle_recording")).toHaveLength(1);
    });
    expect(screen.queryByText("Модели")).toBeNull();
    expect(screen.queryByText("Настройки")).toBeNull();
    act(() => emit("open-settings"));
    await screen.findByRole("heading", { name: "Настройки" });
    fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
    await waitFor(() => expect(screen.queryByText("Выгрузить сейчас")).toBeNull());
    act(() => emit("open-settings"));
    await screen.findByText("Выгрузить сейчас");
    fireEvent.click(screen.getAllByText("Заметка b")[0]);
    await waitFor(() => expect((screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value).toBe("Заметка b"));
  });

  it("has no keys of its own: only the system-wide ones remain", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    for (const key of [
      { key: "ArrowDown", code: "ArrowDown" },
      { key: "j", code: "KeyJ" },
      { key: "Backspace", code: "Backspace", metaKey: true },
      { key: ",", code: "Comma", metaKey: true },
    ]) {
      fireEvent.keyDown(window, key);
    }
    expect((screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value).toBe("Заметка a");
    expect(cmds("delete_item")).toEqual([]);
    expect(screen.queryByRole("heading", { name: "Настройки" })).toBeNull();
  });

  it("one stack: no sidebar filters, search goes to the backend", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    expect(screen.getByRole("heading", { name: "Stack" })).toBeTruthy();
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByText("Архив")).toBeNull();
    expect(cmds("list_items")[0]).toEqual({ query: null, archived: false });
    fireEvent.change(screen.getByPlaceholderText(/Поиск/), { target: { value: "банк" } });
    await waitFor(() => expect(cmds("list_items")).toContainEqual({ query: "банк", archived: false }));
  });

  it("clears the stack only after confirmation", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    fireEvent.click(screen.getByRole("button", { name: "Очистить Stack" }));
    // Modal: the delete shortcut must not reach the list behind it.
    fireEvent.keyDown(window, { key: "Backspace", code: "Backspace", metaKey: true });
    fireEvent.click(screen.getByText("Отменить"));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Очистить Stack" }));
    fireEvent.keyDown(window, { key: "Escape", code: "Escape" });
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect([...cmds("clear_stack"), ...cmds("delete_item")]).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Очистить Stack" }));
    fireEvent.click(screen.getByText("Удалить все"));
    await waitFor(() => expect(cmds("clear_stack")).toEqual([{ profile: "p1" }]));
  });

  it("switches the profile and shows its own stack", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    fireEvent.click(screen.getByRole("button", { name: "Очистить Stack" }));
    const select = screen.getByLabelText("Профиль") as HTMLSelectElement;
    fireEvent.change(select, { target: { value: "p2" } });
    expect(cmds("select_profile")).toEqual([{ id: "p2" }]);
    profiles = { ...profiles, active: "p2" };
    items = [mk("w")];
    await act(async () => emit("profiles-changed"));
    await screen.findAllByText("Заметка w");
    expect(screen.queryByText("Заметка a")).toBeNull();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(select.value).toBe("p2");
  });

  it("creates, renames and deletes profiles in Settings", async () => {
    handlers.create_profile = () => Promise.reject("profile_exists");
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    fireEvent.change(screen.getByLabelText("Профиль"), { target: { value: "manage" } });
    fireEvent.change(await screen.findByLabelText("Новый профиль"), { target: { value: "Личный" } });
    fireEvent.click(screen.getByText("Создать"));
    await screen.findByText("Профиль с таким названием уже есть");
    const name = screen.getByLabelText("Название профиля: Рабочий");
    fireEvent.change(name, { target: { value: "Работа" } });
    fireEvent.blur(name);
    expect(cmds("rename_profile")).toEqual([{ id: "p2", name: "Работа" }]);
    fireEvent.click(screen.getByLabelText("Удалить профиль: Рабочий"));
    expect(cmds("delete_profile")).toEqual([]);
    fireEvent.click(screen.getByText("Удалить со всеми записями (0)"));
    expect(cmds("delete_profile")).toEqual([{ id: "p2" }]);
    expect(cmds("select_profile")).toEqual([]);
  });

  it("archives a note, opens the archive and brings it back", async () => {
    const old = mk("old", { archived: true });
    handlers.list_items = ({ archived }) => (archived ? [old] : items);
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    fireEvent.click(screen.getAllByLabelText("В архив")[1]);
    expect(cmds("archive_item")).toEqual([{ id: "b", archived: true }]);
    expect(screen.queryByText("Заметка b")).toBeNull();

    fireEvent.click(screen.getByLabelText("Открыть архив"));
    await screen.findAllByText("Заметка old");
    expect(screen.queryByText("Заметка a")).toBeNull();
    expect((screen.getByText("Очистить Stack").closest("button") as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getAllByLabelText("Вернуть в Stack")[0]);
    expect(cmds("archive_item")[1]).toEqual({ id: "old", archived: false });

    fireEvent.keyDown(document.body, { key: "Escape" });
    expect((await screen.findAllByText("Заметка a")).length).toBeGreaterThan(0);
  });

  it("gives every picture a place in the album", () => {
    expect(rows([1, 2, 3, 4, 5])).toEqual([[1, 2], [3, 4, 5]]);
    for (let n = 1; n <= 20; n++) {
      const all = Array.from({ length: n }, (_, i) => i);
      expect(rows(all).flat()).toEqual(all);
      expect(Math.max(...rows(all).map((r) => r.length))).toBeLessThanOrEqual(3);
    }
  });

  it("shows the attachments with their words and removes one", async () => {
    items = [
      mk("s", {
        text: "Ане",
        attachments: [
          { id: "p1", kind: "image", path: "/data/attachments/images/1.png", text: "рейс 4471" },
          { id: "p2", kind: "image", path: "/data/attachments/images/2.png", text: "" },
          { id: "v", kind: "audio", path: "/data/attachments/audio/a.wav", text: "Ане" },
          { id: "o", kind: "original", path: null, text: "показать Ане" },
        ],
      }),
    ];
    render(<Stack />);
    expect(await screen.findByText("показать Ане")).toBeTruthy();
    expect(screen.getAllByAltText("Картинка")).toHaveLength(2);

    fireEvent.click(screen.getAllByLabelText("Открыть картинку")[0]);
    expect(screen.getByText("1 / 2")).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Текст с картинки"));
    expect(screen.getByText("рейс 4471")).toBeTruthy();
    fireEvent.keyDown(window, { key: "ArrowRight" });
    expect(screen.getByText("2 / 2")).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Удалить картинку"));
    expect(cmds("remove_attachment")).toEqual([{ id: "s", attachment: "p2" }]);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("switches language: picker saves it, the tree re-renders", async () => {
    handlers.get_language = () => ({ setting: "system", resolved: "ru", system: "ru" });
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    act(() => emit("open-settings"));
    const select = (await screen.findByLabelText(/Язык/)) as HTMLSelectElement;
    expect(select.value).toBe("system");
    fireEvent.change(select, { target: { value: "es" } });
    await waitFor(() => expect(cmds("set_language")).toEqual([{ setting: "es" }]));
    act(() => setLang("es"));
    expect(screen.getByRole("heading", { name: "Ajustes" })).toBeTruthy();
    expect(screen.getByPlaceholderText("Buscar")).toBeTruthy();
  });

  it("the theme follows the system until another is chosen", async () => {
    handlers.get_theme = () => "system";
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    act(() => emit("open-settings"));
    const select = (await screen.findByLabelText("Тема")) as HTMLSelectElement;
    expect(select.selectedOptions[0].text).toBe("Как в системе");
    fireEvent.change(select, { target: { value: "dark" } });
    expect(cmds("set_theme")).toEqual([{ theme: "dark" }]);
    expect(select.value).toBe("dark");
  });

  it("agents get access only after the switch, then each app shows how to connect", async () => {
    handlers.agent_access = () => ({
      on: false,
      misplaced: false,
      clients: [
        { id: "claude-desktop", name: "Claude Desktop", kind: "install", text: "", file: null },
        { id: "codex", name: "Codex", kind: "command", text: "codex mcp add x", file: null },
        { id: "opencode", name: "opencode", kind: "config", text: "{ }", file: "~/.config/opencode/opencode.json" },
      ],
    });
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    act(() => emit("open-settings"));
    const box = (await screen.findByLabelText(/Разрешить агентам/)) as HTMLInputElement;
    expect(screen.queryByText("Установить в Claude Desktop")).toBeNull();
    fireEvent.click(box);
    expect(cmds("set_agent_access")).toEqual([{ on: true }]);
    fireEvent.click(screen.getByText("Установить в Claude Desktop"));
    expect(cmds("install_in_claude_desktop")).toHaveLength(1);
    fireEvent.change(screen.getByLabelText(/Подключить/), { target: { value: "codex" } });
    expect(screen.getByText("codex mcp add x")).toBeTruthy();
    fireEvent.change(screen.getByLabelText(/Подключить/), { target: { value: "opencode" } });
    screen.getByText("Добавьте в ~/.config/opencode/opencode.json:");
  });

  it("a note made before the models are there is no error", async () => {
    items = [mk("a", { job_status: "failed", job_error: "model file missing: /x.gguf" })];
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    expect(screen.queryByText(/Не удалось обработать/)).toBeNull();
  });

  it("trash button on a row deletes that item without opening it", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    const btns = screen.getAllByLabelText("Удалить запись");
    fireEvent.click(btns[btns.length - 1]);
    await waitFor(() => expect(cmds("delete_item")).toHaveLength(1));
    expect(cmds("delete_item")[0]).not.toEqual({ id: "a" });
    expect((screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value).toBe("Заметка a");
  });

  it("adds a suggested tag in one click", async () => {
    render(<Stack />);
    fireEvent.click(await screen.findByText(/\+ покупки/));
    await waitFor(() => expect(cmds("add_tag")).toEqual([{ id: "a", name: "покупки" }]));
  });

  it("does not overwrite a title being edited when the AI result arrives", async () => {
    items = [mk("a", { title: "Заметка", title_source: "placeholder", job_status: "running" })];
    render(<Stack />);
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
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    await act(async () => emit("permission-needed", "screen"));
    fireEvent.click(screen.getByText("Открыть настройки"));
    await waitFor(() => expect(cmds("open_permission_settings")).toEqual([{ pane: "screen" }]));
  });

  it("no microphone: banner without a settings button", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    await act(async () => emit("permission-needed", "no-input"));
    expect(screen.getByText(/Не найден микрофон/)).toBeTruthy();
    expect(screen.queryByText("Открыть настройки")).toBeNull();
  });

  it("a slow older search response does not overwrite a newer one", async () => {
    let release: (v: Item[]) => void = () => {};
    handlers.list_items = (args: { query: string | null }) =>
      args.query === "ба" ? new Promise<Item[]>((r) => (release = r)) : args.query === "банк" ? [mk("z")] : items;
    render(<Stack />);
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

describe("reminders", () => {
  const soon = new Date(2099, 0, 5, 9, 0).getTime();

  it("in an hour by default, other delays, repeats, and an exact date", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    const open = () => fireEvent.click(screen.getByLabelText("Напомнить"));
    const set = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
    const save = async (n: number) => {
      fireEvent.click(screen.getByText("Сохранить"));
      await waitFor(() => expect(cmds("set_reminder")).toHaveLength(n));
      await waitFor(() => expect(screen.queryByText("Сохранить")).toBeNull());
      const { start, repeat } = cmds("set_reminder")[n - 1] as { start: string; repeat: unknown };
      return { repeat, start, minutes: Math.round((new Date(start).getTime() - Date.now()) / 60_000) };
    };
    open();
    expect(await save(1)).toMatchObject({ minutes: 60, repeat: null });
    open();
    set("Сколько", "15");
    set("Напомнить через", "minute");
    set("Повтор", "week");
    expect(await save(2)).toMatchObject({ minutes: 15, repeat: { every: 1, unit: "week" } });
    open();
    set("Сколько", "0");
    fireEvent.click(screen.getByText("Сохранить"));
    screen.getByText(/от 1 до 999/);
    fireEvent.click(screen.getByText("Указать дату и время"));
    set("Дата и время", "2099-01-05T09:00");
    fireEvent.change(screen.getByRole("combobox", { name: "Повтор" }), { target: { value: "custom" } });
    set("Раз в", "3");
    expect(await save(3)).toMatchObject({ start: "2099-01-05T09:00", repeat: { every: 3, unit: "day" } });
  });

  it("the dropdown closes on Esc and on a click outside, without saving", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    const bell = screen.getByLabelText("Напомнить");
    fireEvent.click(bell);
    fireEvent.mouseDown(screen.getByLabelText("Сколько"));
    fireEvent.keyDown(screen.getByLabelText("Сколько"), { key: "Escape" });
    expect(screen.queryByText("Сохранить")).toBeNull();
    fireEvent.click(bell);
    fireEvent.mouseDown(document.body);
    expect(screen.queryByText("Сохранить")).toBeNull();
    expect(cmds("set_reminder")).toEqual([]);
  });

  it("shows and keeps a repeat in minutes", async () => {
    items = [mk("a", { reminder: { start: "2099-01-05T09:00", repeat: { every: 30, unit: "minute" }, next_at: soon } })];
    render(<Stack />);
    const line = (await screen.findAllByText(/раз в 30 мин\./)).find((e) => e.tagName === "BUTTON")!;
    fireEvent.click(line);
    fireEvent.click(screen.getByText("Сохранить"));
    await waitFor(() => expect((cmds("set_reminder")[0] as any).repeat).toEqual({ every: 30, unit: "minute" }));
  });

  it("shows, explains a refusal and removes", async () => {
    items = [
      mk("a", { reminder: { start: "2099-01-05T09:00", repeat: { every: 2, unit: "week" }, next_at: soon } }),
      mk("b", { reminder: { start: "2020-01-05T09:00", repeat: null, next_at: null } }),
    ];
    render(<Stack />);
    const line = (await screen.findAllByText(/раз в 2 нед\./)).find((e) => e.tagName === "BUTTON")!;
    handlers.set_reminder = () => Promise.reject("reminder_past");
    fireEvent.click(line);
    fireEvent.click(screen.getByText("Сохранить"));
    await screen.findByText("Это время уже прошло.");
    fireEvent.click(screen.getByText("Убрать напоминание"));
    await waitFor(() => expect(cmds("remove_reminder")).toEqual([{ id: "a" }]));
    fireEvent.click(document.getElementById("row-b")!);
    await screen.findByText(/^Напомнили/);
  });

  it("opens the item of a clicked notification, also from another profile", async () => {
    let open: string | null = "b";
    handlers.take_open_item = () => {
      const id = open;
      open = null;
      return id;
    };
    const title = () => (screen.getByLabelText("Заголовок") as HTMLTextAreaElement).value;
    render(<Stack />);
    await waitFor(() => expect(title()).toBe("Заметка b"));
    items = [mk("x"), mk("y")];
    profiles = { ...profiles, active: "p2" };
    open = "y";
    await act(async () => {
      emit("profiles-changed");
      emit("open-item");
    });
    await waitFor(() => expect(title()).toBe("Заметка y"));
  });
});

describe("Editing a card", () => {
  const title = () => screen.getByLabelText("Заголовок") as HTMLTextAreaElement;

  it("an AI title that arrives under the cursor is not overwritten on blur", async () => {
    items = [mk("a", { title: "черновик", title_source: "placeholder", job_status: "running" })];
    render(<Stack />);
    await screen.findAllByText("черновик");
    fireEvent.focus(title());
    items = [mk("a", { title: "Заголовок от ИИ" })];
    await act(async () => emit("items-changed"));
    expect(title().value).toBe("Заголовок от ИИ");
    fireEvent.blur(title());
    expect(cmds("set_field")).toEqual([]);
  });

  it("typed text wins over a late AI title", async () => {
    items = [mk("a", { title: "черновик", title_source: "placeholder" })];
    render(<Stack />);
    await screen.findAllByText("черновик");
    fireEvent.focus(title());
    fireEvent.change(title(), { target: { value: "Моё" } });
    items = [mk("a", { title: "Заголовок от ИИ" })];
    await act(async () => emit("items-changed"));
    expect(title().value).toBe("Моё");
    fireEvent.blur(title());
    expect(cmds("set_field")).toEqual([{ id: "a", field: "title", value: "Моё" }]);
  });

  it("an unfinished edit is saved when Settings replace the card", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    fireEvent.change(title(), { target: { value: "Новое имя" } });
    act(() => emit("open-settings"));
    await screen.findByRole("heading", { name: "Настройки" });
    expect(cmds("set_field")).toEqual([{ id: "a", field: "title", value: "Новое имя" }]);
  });

  it("a new capture does not replace the card being edited", async () => {
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    fireEvent.focus(title());
    items = [mk("new"), ...items];
    await act(async () => emit("items-changed"));
    await screen.findAllByText("Заметка new");
    expect(title().value).toBe("Заметка a");
  });

  it("holding Backspace in the tag field does not delete the tags", async () => {
    items = [mk("a", { tags: [{ id: "t1", name: "работа" }] })];
    render(<Stack />);
    await screen.findAllByText("Заметка a");
    const input = document.querySelector(".tag-input")!;
    fireEvent.keyDown(input, { key: "Backspace", repeat: true });
    expect(cmds("remove_tag")).toEqual([]);
    fireEvent.keyDown(input, { key: "Backspace" });
    expect(cmds("remove_tag")).toEqual([{ id: "a", tagId: "t1" }]);
  });
});
