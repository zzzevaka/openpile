// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { calls, emit, handlers, resetMock } from "./tauriMock";
import { Models } from "./Models";

const A = { file: "a-Q4.gguf", label: "a-Q4", size: 5_000_000_000 };
const B = { file: "hf/o/r/b-Q8.gguf", label: "b-Q8", size: 9_000_000_000 };
let active: string;
let download: unknown;

beforeEach(() => {
  resetMock();
  active = A.file;
  download = null;
  handlers.list_models = ({ kind }) => (kind === "llama" ? { active, installed: [A, B] } : { active: "", installed: [] });
  handlers.download_state = () => download;
  handlers.hf_files = () => [
    { path: "b-F16.gguf", size: 16_000_000_000 },
    { path: "b-Q4_K_M.gguf", size: 5_000_000_000 },
  ];
});
afterEach(cleanup);

const args = (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args);

describe("Models", () => {
  it("switches the active model", async () => {
    render(<Models notes screenshots audio />);
    fireEvent.click(await screen.findByLabelText(/b-Q8/, { selector: "input" }));
    expect(args("select_model")).toEqual([{ kind: "llama", file: B.file }]);
    active = B.file;
    await act(async () => emit("models-changed"));
    expect((screen.getByLabelText(/b-Q8/, { selector: "input" }) as HTMLInputElement).checked).toBe(true);
  });

  it("deletes only an inactive model, on the second click", async () => {
    render(<Models notes screenshots audio />);
    fireEvent.click(await screen.findByLabelText("Удалить модель: b-Q8"));
    expect(screen.queryByLabelText("Удалить модель: a-Q4")).toBeNull();
    expect(args("delete_model")).toEqual([]);
    fireEvent.click(screen.getByText("Удалить с диска"));
    expect(args("delete_model")).toEqual([{ kind: "llama", file: B.file }]);
  });

  it("finds files in a repository and downloads the chosen one", async () => {
    render(<Models notes screenshots audio />);
    const [repo] = await screen.findAllByLabelText(/Репозиторий/);
    fireEvent.change(repo, { target: { value: "o/r" } });
    fireEvent.click(screen.getAllByText("Найти файлы")[0]);
    const select = (await screen.findByLabelText("Файл модели")) as HTMLSelectElement;
    expect(select.value).toBe("b-Q4_K_M.gguf");
    handlers.download_model = () => new Promise(() => {});
    download = { kind: "llama", label: "b-Q4_K_M", done: 1e9, total: 5e9, phase: "downloading", error: null };
    fireEvent.click(screen.getByText("Скачать"));
    expect(args("download_model")).toEqual([{ kind: "llama", repo: "o/r", file: "b-Q4_K_M.gguf" }]);
    await screen.findByRole("progressbar");
    fireEvent.click(screen.getByText("Отменить"));
    await waitFor(() => expect(args("cancel_download")).toHaveLength(1));
  });

  it("explains repository and download errors", async () => {
    handlers.hf_files = () => Promise.reject("hf_no_mmproj");
    download = { kind: "llama", label: "b", done: 0, total: 1, phase: "failed", error: "bad_checksum" };
    render(<Models notes screenshots audio />);
    expect((await screen.findByRole("status")).textContent).toContain("контрольная сумма");
    fireEvent.click(screen.getAllByText("Найти файлы")[0]);
    await screen.findByText(/mmproj/);
  });

  it("turned-off audio hides its model; the card model stays for text notes", async () => {
    const { rerender } = render(<Models notes screenshots audio />);
    fireEvent.click(await screen.findByLabelText("Расшифровывать аудиозаписи"));
    fireEvent.click(screen.getByLabelText("Обрабатывать скриншоты с помощью AI"));
    expect(args("set_processing")).toEqual([{ kind: "audio", on: false }, { kind: "screenshot", on: false }]);
    rerender(<Models notes screenshots={false} audio={false} />);
    expect(screen.queryByText("Распознавание речи")).toBeNull();
    expect(screen.getByText("Карточки: текстовые заметки")).toBeTruthy();
  });
});
