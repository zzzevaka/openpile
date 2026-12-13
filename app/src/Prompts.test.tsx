// @vitest-environment jsdom
import "./tauriMock";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import { PromptSettings } from "./Prompts";
import { calls, handlers, resetMock } from "./tauriMock";

let card: { text: string; custom: boolean };

beforeEach(() => {
  resetMock();
  card = { text: "исходный", custom: false };
  handlers.prompts = () => [{ kind: "card", ...card }, { kind: "reminder", text: "r", custom: false }];
  handlers.set_prompt = ({ text }) => {
    card = text === null ? { text: "исходный", custom: false } : { text, custom: true };
  };
});
afterEach(cleanup);

const saved = () => calls.filter((c) => c.cmd === "set_prompt").map((c) => c.args);
const field = () => screen.getByLabelText("Заголовок, описание и теги") as HTMLTextAreaElement;

it("changes a prompt and brings the original back", async () => {
  render(<PromptSettings />);
  await screen.findByText("Заголовок, описание и теги");
  expect(screen.queryByText("Вернуть исходный")).toBeNull();
  fireEvent.change(field(), { target: { value: "мой" } });
  fireEvent.click(screen.getAllByText("Сохранить")[0]);
  fireEvent.click(await screen.findByText("Вернуть исходный"));
  await waitFor(() => expect(field().value).toBe("исходный"));
  expect(saved()).toEqual([{ kind: "card", text: "мой" }, { kind: "card", text: null }]);
});

it("keeps the text when it is refused", async () => {
  handlers.set_prompt = () => Promise.reject("prompt_too_long");
  render(<PromptSettings />);
  await screen.findByText("Заголовок, описание и теги");
  fireEvent.change(field(), { target: { value: "длинный" } });
  fireEvent.click(screen.getAllByText("Сохранить")[0]);
  await screen.findByText(/не больше 8000/);
  expect(field().value).toBe("длинный");
});
