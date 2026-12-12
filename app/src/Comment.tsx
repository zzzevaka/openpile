import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, CommentTarget, thumbUrl } from "./api";
import { fmtSecs } from "./format";
import { errorText, useT } from "./i18n";
import { CheckIcon, MicIcon } from "./icons";

type Voice = "off" | "recording" | "transcribing";

/**
 * Dialog after a screenshot: an optional comment, typed or dictated.
 * The screenshot is already saved, so Esc only skips the comment.
 */
export function Comment() {
  const t = useT();
  const [target, setTarget] = useState<CommentTarget | null>(null);
  const [text, setText] = useState("");
  const [voice, setVoiceState] = useState<Voice>("off");
  const [secs, setSecs] = useState(0);
  // Speech recognition can be turned off in Settings.
  const [canDictate, setCanDictate] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  // Async answers must see the current values, not those of the render that asked.
  const targetId = useRef<string | null>(null);
  const textRef = useRef("");
  const voiceRef = useRef<Voice>("off");
  const saveWhenReady = useRef(false);

  const edit = (value: string) => {
    textRef.current = value;
    setText(value);
  };
  const setVoice = (v: Voice) => {
    voiceRef.current = v;
    setVoiceState(v);
  };

  const close = (comment: string | null) => {
    targetId.current = null;
    api.saveComment(comment);
  };

  const dictate = async () => {
    const id = targetId.current;
    if (!id || voiceRef.current === "transcribing") return;
    setError(null);
    if (voiceRef.current === "off") {
      setVoice("recording");
      setSecs(0);
      try {
        await api.startDictation();
      } catch (e) {
        if (targetId.current !== id) return;
        setVoice("off");
        setError(errorText(e));
      }
      return;
    }
    setVoice("transcribing");
    try {
      const said = await api.stopDictation();
      if (targetId.current !== id) return; // dialog closed meanwhile
      if (said) edit([textRef.current.trim(), said].filter(Boolean).join(" "));
      if (saveWhenReady.current) return close(textRef.current);
    } catch (e) {
      if (targetId.current !== id) return;
      setError(errorText(e));
    }
    saveWhenReady.current = false;
    setVoice("off");
    input.current?.focus();
  };

  /** Enter while dictating: finish the dictation first, then save. */
  const save = () => {
    if (!targetId.current) return;
    if (voiceRef.current === "off") return close(textRef.current);
    saveWhenReady.current = true;
    if (voiceRef.current === "recording") dictate();
  };

  useEffect(() => {
    const open = async () => {
      const next = await api.commentTarget();
      if (next && next.id !== targetId.current) {
        targetId.current = next.id;
        saveWhenReady.current = false;
        setTarget(next);
        edit("");
        setVoice("off");
        setError(null);
        api.status().then((s) => s && setCanDictate(s.process_audio));
      }
      input.current?.focus();
    };
    open();
    const subs = [listen("comment-shown", open), listen("comment-dictate", () => dictate())];
    return () => subs.forEach((p) => p.then((f) => f()));
  }, []);

  useEffect(() => {
    if (voice !== "recording") return;
    const timer = setInterval(async () => {
      const s = await api.recordingState();
      if (s) setSecs(s.secs);
    }, 250);
    return () => clearInterval(timer);
  }, [voice]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      if (targetId.current) close(null);
    } else if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing && (e.target as HTMLElement).tagName !== "BUTTON") {
      e.preventDefault();
      save();
    }
  };

  return (
    <div className="qa" role="dialog" aria-label={t("comment")} onKeyDown={onKey}>
      <div className="cm-body">
        {target && <img className="cm-thumb" src={thumbUrl(target.path)} alt={t("screenshot")} />}
        <textarea
          ref={input}
          className="qa-text"
          placeholder={t("commentPlaceholder")}
          aria-label={t("comment")}
          value={text}
          onChange={(e) => edit(e.target.value)}
        />
      </div>
      <div className="qa-bottom">
        {canDictate && (
          <button
            className={"icon-btn" + (voice === "recording" ? " rec" : "")}
            onClick={dictate}
            disabled={voice === "transcribing"}
            title={voice === "recording" ? t("stopDictation") : t("dictate")}
            aria-label={voice === "recording" ? t("stopDictation") : t("dictate")}
          >
            <MicIcon />
          </button>
        )}
        {error ? (
          <span className="qa-err">{error}</span>
        ) : (
          <span className="qa-hint">
            {voice === "recording" ? fmtSecs(secs) : voice === "transcribing" ? t("transcribing") : t("commentHint")}
          </span>
        )}
        <span className="grow" />
        <button className="icon-btn" onClick={save} title={t("saveHint")} aria-label={t("save")}>
          <CheckIcon />
        </button>
      </div>
    </div>
  );
}
