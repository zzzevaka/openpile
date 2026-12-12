// @vitest-environment jsdom
import "./tauriMock";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { calls, handlers, resetMock } from "./tauriMock";
import { Recorder } from "./Recorder";

beforeEach(() => {
  resetMock();
  handlers.recording_state = () => ({ secs: 75, level: 0.25 });
});
afterEach(cleanup);

const cmds = (name: string) => calls.filter((c) => c.cmd === name);

describe("Recorder", () => {
  it("shows the timer and the level", async () => {
    render(<Recorder />);
    await screen.findByText("1:15");
    const bar = screen.getByLabelText("Уровень звука").firstElementChild as HTMLElement;
    expect(bar.style.width).toBe("50%");
  });

  it("Enter saves, Esc cancels, buttons do the same", async () => {
    render(<Recorder />);
    await screen.findByText("1:15");
    fireEvent.keyDown(window, { key: "Enter" });
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.click(screen.getByText("Сохранить ↵"));
    fireEvent.click(screen.getByText("Отмена esc"));
    await waitFor(() => {
      expect(cmds("save_recording")).toHaveLength(2);
      expect(cmds("cancel_recording")).toHaveLength(2);
    });
  });
});
