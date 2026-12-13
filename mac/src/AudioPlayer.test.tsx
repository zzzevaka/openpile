// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resetMock } from "./tauriMock";
import { AudioPlayer } from "./AudioPlayer";

class Node {
  buffer: unknown = null;
  onended: (() => void) | null = null;
  startedAt: number | null = null;
  connect() {}
  start(_when: number, offset: number) {
    this.startedAt = offset;
  }
  stop() {
    this.onended?.();
  }
}
let nodes: Node[];
let ctx: { currentTime: number; closed: boolean; state: string };

beforeEach(() => {
  resetMock();
  nodes = [];
  class Ctx {
    currentTime = 0;
    closed = false;
    state = "suspended";
    destination = {};
    constructor() {
      ctx = this;
    }
    createBufferSource() {
      const n = new Node();
      nodes.push(n);
      return n;
    }
    async decodeAudioData() {
      return { duration: 10 };
    }
    async resume() {
      this.state = "running";
    }
    close() {
      this.closed = true;
    }
  }
  vi.stubGlobal("AudioContext", Ctx);
  vi.stubGlobal("fetch", async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(1) }));
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("AudioPlayer", () => {
  it("plays, pauses and continues from the same place", async () => {
    const { unmount } = render(<AudioPlayer src="asset://a.wav" />);
    fireEvent.click(screen.getByLabelText("Воспроизвести"));
    const pause = await screen.findByLabelText("Пауза");
    expect(nodes[0].startedAt).toBe(0);
    expect(ctx.state).toBe("running");
    ctx.currentTime = 4;
    fireEvent.click(pause);
    expect(screen.getByText("0:04 / 0:10")).toBeTruthy();
    ctx.currentTime = 60;
    fireEvent.click(screen.getByLabelText("Воспроизвести"));
    expect(nodes[1].startedAt).toBe(4);
    unmount();
    expect(ctx.closed).toBe(true);
  });

  it("seeks while playing and rewinds at the end", async () => {
    render(<AudioPlayer src="asset://a.wav" />);
    fireEvent.click(screen.getByLabelText("Воспроизвести"));
    await screen.findByLabelText("Пауза");
    fireEvent.change(screen.getByRole("slider"), { target: { value: "7" } });
    expect(nodes[1].startedAt).toBe(7);
    act(() => nodes[1].onended?.());
    expect(screen.getByText("0:00 / 0:10")).toBeTruthy();
    expect(screen.getByLabelText("Воспроизвести")).toBeTruthy();
  });

  it("shows a load error and can be tried again", async () => {
    vi.stubGlobal("fetch", async () => ({ ok: false, status: 404 }));
    render(<AudioPlayer src="asset://a.wav" />);
    fireEvent.click(screen.getByLabelText("Воспроизвести"));
    await screen.findByText(/404/);
    expect((screen.getByLabelText("Воспроизвести") as HTMLButtonElement).disabled).toBe(false);
  });
});
