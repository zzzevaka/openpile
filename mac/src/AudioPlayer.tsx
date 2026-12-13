import { useEffect, useRef, useState } from "react";
import { fmtSecs } from "./format";
import { errorText, useT } from "./i18n";
import { PauseIcon, PlayIcon } from "./icons";
import { waveform } from "./waveform";

const BARS = 56;

/** Our recordings are 16 kHz mono; decoding at that rate keeps memory low. */
const RATE = 16000;

interface Playback {
  ctx: AudioContext;
  /** Set once the file is decoded. */
  buffer?: AudioBuffer;
  /** The playing node; null while paused. */
  node: AudioBufferSourceNode | null;
  /** `ctx.currentTime` at which position 0 would have started. */
  origin: number;
}

/**
 * Plays a recording with Web Audio, from memory.
 *
 * Not <audio>: WebKit streams it from our asset:// scheme through this page's
 * main thread, while that thread can wait synchronously for the media process
 * to activate audio. The media process then waits for data from here, and the
 * whole window stops responding (only scrolling still works).
 */
export function AudioPlayer({ src }: { src: string }) {
  const t = useT();
  /** Where to start: the place may be chosen before the file is decoded. */
  const start = useRef(0);
  const pb = useRef<Playback | null>(null);
  const [state, setState] = useState<"idle" | "loading" | "playing" | "paused">("idle");
  const [pos, setPos] = useState(0);
  const [duration, setDuration] = useState(0);
  const [error, setError] = useState<string | null>(null);

  useEffect(
    () => () => {
      pb.current?.ctx.close();
      pb.current = null;
    },
    [],
  );

  // The shape and the length are there before it is played.
  const [bars, setBars] = useState<number[]>(() => Array(BARS).fill(0));
  useEffect(() => {
    let current = true;
    fetch(src)
      .then((r) => (r.ok ? r.arrayBuffer() : null))
      .then((file) => {
        const wave = current && file && waveform(file, BARS);
        if (!wave) return;
        setBars(wave.bars);
        setDuration(wave.duration);
      })
      .catch(() => {}); // playing it tells the error
    return () => {
      current = false;
    };
  }, [src]);

  const position = (p: Playback) => Math.min(Math.max(p.ctx.currentTime - p.origin, 0), p.buffer?.duration ?? 0);

  const stop = (p: Playback) => {
    const node = p.node;
    p.node = null; // first: `onended` also fires for stop()
    node?.stop();
  };

  const playFrom = (p: Playback, at: number) => {
    stop(p);
    const node = p.ctx.createBufferSource();
    node.buffer = p.buffer!;
    node.connect(p.ctx.destination);
    node.onended = () => {
      if (p.node !== node) return;
      p.node = null;
      setPos(0);
      setState("paused");
    };
    p.node = node;
    p.origin = p.ctx.currentTime - at;
    node.start(0, at);
    // WebKit suspends the context of a hidden window.
    if (p.ctx.state !== "running") p.ctx.resume();
    setState("playing");
  };

  const toggle = async () => {
    setError(null);
    const current = pb.current;
    if (current?.buffer) {
      if (current.node) {
        setPos(position(current));
        stop(current);
        setState("paused");
      } else {
        playFrom(current, pos);
      }
      return;
    }
    if (current) return; // still loading
    // Created before any await: WebKit starts audio only inside the click.
    const p: Playback = { ctx: new AudioContext({ sampleRate: RATE }), node: null, origin: 0 };
    pb.current = p;
    setState("loading");
    try {
      const resp = await fetch(src);
      if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
      p.buffer = await p.ctx.decodeAudioData(await resp.arrayBuffer());
      if (pb.current !== p) return; // closed meanwhile
      setDuration(p.buffer.duration);
      playFrom(p, start.current);
    } catch (e) {
      if (pb.current !== p) return;
      pb.current = null;
      p.ctx.close();
      setState("idle");
      setError(errorText(e));
    }
  };

  const seek = (to: number) => {
    const p = pb.current;
    setPos(to);
    start.current = to;
    if (p?.node) playFrom(p, to);
  };

  useEffect(() => {
    if (state !== "playing") return;
    const timer = setInterval(() => {
      if (pb.current?.node) setPos(position(pb.current));
    }, 200);
    return () => clearInterval(timer);
  }, [state]);

  const label = state === "playing" ? t("pause") : t("play");
  return (
    <div className="player">
      <button className="play" onClick={toggle} disabled={state === "loading"} title={label} aria-label={label}>
        {state === "playing" ? <PauseIcon /> : <PlayIcon />}
      </button>
      <div className="wave">
        {bars.map((b, i) => (
          <i key={i} className={duration && i < (pos / duration) * BARS ? "played" : ""} style={{ height: 3 + b * 25 }} />
        ))}
        <input
          type="range"
          min={0}
          max={duration || 1}
          step={0.1}
          value={pos}
          disabled={!duration}
          onChange={(e) => seek(Number(e.target.value))}
          aria-label={t("playPosition")}
        />
      </div>
      {error ? (
        <span className="err small">{error}</span>
      ) : (
        <span className="muted small">
          {fmtSecs(Math.floor(pos))}
          {duration > 0 && ` / ${fmtSecs(Math.round(duration))}`}
        </span>
      )}
    </div>
  );
}
