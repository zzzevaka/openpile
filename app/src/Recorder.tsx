import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, RecordingState } from "./api";
import { fmtSecs } from "./format";
import { useT } from "./i18n";

const BARS = 26;
const POLL_MS = 90;

/** Recording pill: timer, live waveform, cancel (Esc) and save (Enter). */
export function Recorder() {
  const t = useT();
  const [rec, setRec] = useState<RecordingState | null>(null);
  const [wave, setWave] = useState<number[]>(() => Array(BARS).fill(0));

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const s = await api.recordingState();
        if (!alive) return;
        setRec(s);
        if (s) setWave((w) => [...w.slice(1), s.level]);
      } catch {
        /* window is hidden between recordings */
      }
    };
    poll();
    const timer = setInterval(poll, POLL_MS);
    const un = listen("recorder-shown", () => {
      setWave(Array(BARS).fill(0));
      poll();
    });
    return () => {
      alive = false;
      clearInterval(timer);
      un.then((f) => f());
    };
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Enter" && !e.isComposing) {
        e.preventDefault();
        api.saveRecording();
      } else if (e.key === "Escape") {
        e.preventDefault();
        api.cancelRecording();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="rec-pill" role="dialog" aria-label={t("voiceRecording")} data-tauri-drag-region>
      <span className="rec-dot" aria-hidden="true" data-tauri-drag-region />
      <span className="rec-time" data-tauri-drag-region>
        {fmtSecs(rec?.secs ?? 0)}
      </span>
      <div className="rec-wave" aria-label={t("level")}>
        {wave.map((l, i) => (
          // Speech peaks sit well below 1.0: a square root keeps quiet speech visible.
          <i key={i} style={{ height: `${Math.round(3 + Math.sqrt(Math.min(1, l)) * 25)}px` }} />
        ))}
      </div>
      <button className="rec-btn rec-cancel" onClick={() => api.cancelRecording()} title={t("cancelHint")} aria-label={t("cancel")}>
        <svg viewBox="0 0 14 14" aria-hidden="true">
          <path d="M3 3l8 8M11 3l-8 8" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
        </svg>
      </button>
      <button className="rec-btn rec-save" onClick={() => api.saveRecording()} title={t("saveHint")} aria-label={t("save")}>
        <svg viewBox="0 0 14 14" aria-hidden="true">
          <path d="M2.5 7.5l3 3 6-7" stroke="currentColor" strokeWidth="2" fill="none" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>
    </div>
  );
}
