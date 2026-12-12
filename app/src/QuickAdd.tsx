import { useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { errorText, useT } from "./i18n";

/** 480×200 floating window. Enter saves, Shift+Enter new line, Esc closes. */
export function QuickAdd() {
  const t = useT();
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [profile, setProfile] = useState<string | null>(null);
  const ref = useRef<HTMLTextAreaElement>(null);
  // Enter held or pressed twice must not create the note twice.
  const saving = useRef(false);

  useEffect(() => {
    // Where the note goes; with a single profile there is nothing to tell.
    const loadProfile = async () => {
      const data = await api.listProfiles();
      const many = data && data.profiles.length > 1;
      setProfile(many ? (data.profiles.find((p) => p.id === data.active)?.name ?? null) : null);
    };
    const subs = [
      listen("quickadd-shown", () => {
        setError(null);
        ref.current?.focus();
      }),
      listen("profiles-changed", loadProfile),
    ];
    loadProfile();
    ref.current?.focus();
    return () => subs.forEach((p) => p.then((f) => f()));
  }, []);

  const save = async () => {
    if (!text.trim() || saving.current) return;
    saving.current = true;
    try {
      await api.quickAdd(text);
      setText("");
    } catch (e) {
      setError(errorText(e));
    } finally {
      saving.current = false;
    }
  };

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      api.hideQuickAdd();
    } else if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      save();
    }
  };

  return (
    <div className="qa" onKeyDown={onKey}>
      <textarea
        ref={ref}
        className="qa-text"
        placeholder={t("qaPlaceholder")}
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="qa-bottom">
        {error ? <span className="qa-err">{error}</span> : <span className="qa-hint">{t("qaHint")}</span>}
        <span className="grow" />
        {profile && <span className="chip">{profile}</span>}
      </div>
    </div>
  );
}
