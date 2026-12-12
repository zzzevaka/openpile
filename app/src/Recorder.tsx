import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, RecordingState } from "./api";
import { fmtSecs } from "./format";

/** Floating panel shown while recording. Enter saves, Esc cancels. */
export function Recorder() {
  const [rec, setRec] = useState<RecordingState | null>(null);

  useEffect(() => {
    let alive = true;
    const poll = async () => {
      try {
        const s = await api.recordingState();
        if (alive) setRec(s);
      } catch {
        /* window is hidden between recordings */
      }
    };
    poll();
    const t = setInterval(poll, 150);
    const un = listen("recorder-shown", () => poll());
    return () => {
      alive = false;
      clearInterval(t);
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

  // Speech peaks sit well below 1.0: a square root makes the meter readable.
  const level = Math.min(1, Math.sqrt(rec?.level ?? 0));

  return (
    <div className="rec-panel" role="dialog" aria-label="Запись голоса">
      <div className="rec-top">
        <span className="rec-dot" aria-hidden="true" />
        <span className="rec-time">{fmtSecs(rec?.secs ?? 0)}</span>
        <div className="rec-meter" aria-label="Уровень звука">
          <div style={{ width: `${Math.round(level * 100)}%` }} />
        </div>
      </div>
      <div className="rec-bottom">
        <span className="qa-hint">запись идёт, можно переключиться в другое окно</span>
        <span className="grow" />
        <button onClick={() => api.cancelRecording()}>Отмена esc</button>
        <button className="primary" onClick={() => api.saveRecording()}>Сохранить ↵</button>
      </div>
    </div>
  );
}
