// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { calls, handlers, resetMock } from "./tauriMock";
import type { RuntimeStatus, Status } from "./api";
import { ModelSetup } from "./ModelSetup";

const rt = (name: string, model_present: boolean): RuntimeStatus => ({
  name, model_present, model: "m", state: "stopped", pid: null, binary: "/b", idle_secs: null, last_error: null,
});
const status = (llama: boolean, whisper: boolean, audio = true): Status => ({
  runtimes: [rt("llama-server", llama), rt("whisper-server", whisper)],
  pending: 0, recording_secs: null, screen_permission: true, data_dir: "/d",
  process_screenshots: true, process_audio: audio,
});

beforeEach(resetMock);
afterEach(cleanup);

describe("ModelSetup", () => {
  it("stays away when nothing needed is missing", () => {
    const { container, rerender } = render(<ModelSetup status={status(true, true)} onDone={() => {}} />);
    expect(container.innerHTML).toBe("");
    rerender(<ModelSetup status={status(true, false, false)} onDone={() => {}} />);
    expect(container.innerHTML).toBe("");
  });

  it("downloads the defaults, shows progress and can be cancelled", async () => {
    let state: unknown = null;
    handlers.download_state = () => state;
    handlers.download_default_models = () => new Promise(() => {});
    render(<ModelSetup status={status(false, false)} onDone={() => {}} />);
    state = { kind: "llama", label: "Qwen", done: 1e9, total: 6e9, phase: "downloading", error: null };
    fireEvent.click(screen.getByText("Скачать модели"));
    await screen.findByRole("progressbar");
    fireEvent.click(screen.getByText("Отменить"));
    await waitFor(() => expect(calls.some((c) => c.cmd === "cancel_download")).toBe(true));
  });

  it("shows a failure and lets the user try again", async () => {
    handlers.download_state = () => ({ kind: "llama", label: "Qwen", done: 0, total: 0, phase: "failed", error: "bad_checksum" });
    render(<ModelSetup status={status(false, true)} onDone={() => {}} />);
    await screen.findByText(/^Qwen: /);
    fireEvent.click(screen.getByText("Скачать модели"));
    expect(calls.some((c) => c.cmd === "download_default_models")).toBe(true);
  });
});
