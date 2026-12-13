import { expect, it } from "vitest";
import { waveform } from "./waveform";

/** One second at 8 kHz: the first half silent, the second half at `level`. */
function wav(level: number): ArrayBuffer {
  const n = 8000;
  const view = new DataView(new ArrayBuffer(44 + n * 2));
  const tag = (at: number, s: string) => [...s].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  tag(0, "RIFF");
  tag(8, "WAVEfmt ");
  view.setUint32(16, 16, true);
  view.setUint16(22, 1, true);
  view.setUint32(28, n * 2, true);
  view.setUint16(34, 16, true);
  tag(36, "data");
  view.setUint32(40, n * 2, true);
  for (let i = n / 2; i < n; i++) view.setInt16(44 + i * 2, i % 2 ? level : -level, true);
  return view.buffer as ArrayBuffer;
}

it("draws the loud part high and knows the length", () => {
  expect(waveform(wav(8192), 4)).toEqual({ bars: [0, 0, 1, 1], duration: 1 });
});

it("takes nothing but WAV", () => {
  expect(waveform(new ArrayBuffer(1), 4)).toBeNull();
  expect(waveform(new ArrayBuffer(100), 4)).toBeNull();
});
