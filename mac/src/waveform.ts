export interface Waveform {
  /** The loudest moment of each part, 0 to 1; the loudest of all is 1. */
  bars: number[];
  duration: number;
}

/** Of a 16-bit PCM WAV, as all recordings are. Null for anything else. */
export function waveform(file: ArrayBuffer, count: number): Waveform | null {
  const view = new DataView(file);
  const tag = (at: number) => String.fromCharCode(...new Uint8Array(file, at, 4));
  if (file.byteLength < 12 || tag(0) !== "RIFF" || tag(8) !== "WAVE") return null;
  let bytesPerSecond = 0;
  let channels = 1;
  for (let at = 12; at + 8 <= file.byteLength; ) {
    const size = view.getUint32(at + 4, true);
    const body = at + 8;
    if (tag(at) === "fmt " && body + 16 <= file.byteLength) {
      if (view.getUint16(body + 14, true) !== 16) return null;
      channels = view.getUint16(body + 2, true);
      bytesPerSecond = view.getUint32(body + 8, true);
    } else if (tag(at) === "data" && bytesPerSecond) {
      // The size is wrong in a file whose recording was cut off.
      const samples = Math.floor(Math.min(size, file.byteLength - body) / 2);
      const peaks = Array.from({ length: count }, (_, i) => {
        let peak = 0;
        const end = Math.floor(((i + 1) * samples) / count);
        for (let s = Math.floor((i * samples) / count); s < end; s += channels) {
          peak = Math.max(peak, Math.abs(view.getInt16(body + s * 2, true)));
        }
        return peak / 32768;
      });
      const loudest = Math.max(...peaks, 0.02); // noise alone stays low
      return { bars: peaks.map((p) => Math.sqrt(p / loudest)), duration: (samples * 2) / bytesPerSecond };
    }
    at = body + size + (size % 2);
  }
  return null;
}
