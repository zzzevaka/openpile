// @vitest-environment jsdom
import "./tauriMock";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { calls, emit, handlers, resetMock } from "./tauriMock";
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
    const bars = screen.getByLabelText("Уровень звука").children;
    expect(bars).toHaveLength(26);
    await waitFor(() => expect((bars[bars.length - 1] as HTMLElement).style.height).toBe("16px"));
  });

  it("Enter saves, Esc cancels, buttons do the same", async () => {
    render(<Recorder />);
    await screen.findByText("1:15");
    fireEvent.keyDown(window, { key: "Enter" });
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent.click(screen.getByLabelText("Сохранить"));
    fireEvent.click(screen.getByLabelText("Отменить"));
    await waitFor(() => {
      expect(cmds("save_recording")).toHaveLength(2);
      expect(cmds("cancel_recording")).toHaveLength(2);
    });
  });

  it("asks for the state only while something is recorded", async () => {
    handlers.recording_state = () => null;
    render(<Recorder />);
    await act(() => new Promise((r) => setTimeout(r, 300)));
    expect(cmds("recording_state")).toHaveLength(1);
    handlers.recording_state = () => ({ secs: 5, level: 0 });
    await act(async () => emit("recorder-shown"));
    await screen.findByText("0:05");
    await waitFor(() => expect(cmds("recording_state").length).toBeGreaterThan(3));
  });
});
