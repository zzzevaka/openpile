// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { calls, emit, handlers, resetMock } from "./tauriMock";
import { Comment } from "./Comment";

let target: { id: string; path: string } | null;
beforeEach(() => {
  resetMock();
  target = { id: "s1", path: "/data/attachments/images/s1.png" };
  handlers.comment_target = () => target;
  handlers.stop_dictation = () => "оплатить счёт";
});
afterEach(cleanup);

const saved = () => calls.filter((c) => c.cmd === "save_comment").map((c) => c.args);
const open = async () => {
  render(<Comment />);
  await screen.findByAltText("Скриншот");
  return screen.getByRole("textbox") as HTMLTextAreaElement;
};

describe("Comment", () => {
  it("Enter saves the text once", async () => {
    const input = await open();
    fireEvent.change(input, { target: { value: "показать Ане" } });
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    expect(saved()).toEqual([]);
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(saved()).toEqual([{ text: "показать Ане" }]);
  });

  it("Esc skips the comment", async () => {
    const input = await open();
    fireEvent.change(input, { target: { value: "черновик" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect(saved()).toEqual([{ text: null }]);
  });

  it("dictation is added to the typed text", async () => {
    const input = await open();
    fireEvent.change(input, { target: { value: "Срочно:" } });
    fireEvent.click(screen.getByLabelText("Надиктовать"));
    fireEvent.click(await screen.findByLabelText("Закончить диктовку"));
    await waitFor(() => expect(input.value).toBe("Срочно: оплатить счёт"));
    expect(saved()).toEqual([]);
  });

  it("Enter while dictating waits for the text, then saves", async () => {
    const input = await open();
    await act(async () => emit("comment-dictate"));
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(saved()).toEqual([{ text: "оплатить счёт" }]));
  });

  it("a transcript that arrives after Esc does not leak into the next screenshot", async () => {
    let finish: (s: string) => void = () => {};
    handlers.stop_dictation = () => new Promise<string>((r) => (finish = r));
    const input = await open();
    await act(async () => emit("comment-dictate"));
    await act(async () => emit("comment-dictate"));
    fireEvent.keyDown(input, { key: "Escape" });
    target = { id: "s2", path: "/data/attachments/images/s2.png" };
    await act(async () => emit("comment-shown"));
    await act(async () => finish("старое"));
    expect(input.value).toBe("");
    expect(saved()).toEqual([{ text: null }]);
  });

  it("shows why dictation did not start", async () => {
    handlers.start_dictation = () => Promise.reject("no_mic");
    await open();
    fireEvent.click(screen.getByLabelText("Надиктовать"));
    await screen.findByText(/Не найден микрофон/);
  });

  it("has no dictation when speech recognition is off", async () => {
    handlers.status = () => ({ process_audio: false });
    await open();
    await waitFor(() => expect(screen.queryByLabelText("Надиктовать")).toBeNull());
  });
});
