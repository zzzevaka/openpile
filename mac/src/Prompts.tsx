import { useEffect, useState } from "react";
import { api, Prompt, PromptKind } from "./api";
import { errorText, Key, useT } from "./i18n";

const LABEL: Record<PromptKind, Key> = { card: "promptCard", reminder: "promptReminder" };
const HINT: Record<PromptKind, Key> = { card: "promptCardHint", reminder: "promptReminderHint" };

/** The instructions for the model: changed by few, so folded away. */
export function PromptSettings() {
  const t = useT();
  const [prompts, setPrompts] = useState<Prompt[]>([]);
  const load = async () => setPrompts((await api.prompts()) ?? []);
  useEffect(() => {
    load();
  }, []);
  return (
    <>
      {prompts.map((p) => (
        <details className="prompt" key={p.kind}>
          <summary>
            {t(LABEL[p.kind])}
            {p.custom && <span className="muted small"> · {t("promptChanged")}</span>}
          </summary>
          <PromptEditor key={p.text} prompt={p} onSaved={load} />
        </details>
      ))}
    </>
  );
}

function PromptEditor({ prompt, onSaved }: { prompt: Prompt; onSaved: () => Promise<void> }) {
  const t = useT();
  const [text, setText] = useState(prompt.text);
  const [error, setError] = useState<string | null>(null);

  const save = async (next: string | null) => {
    try {
      await api.setPrompt(prompt.kind, next);
      setError(null);
      await onSaved();
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <>
      <p className="muted small">{t(HINT[prompt.kind])}</p>
      <textarea
        rows={14}
        value={text}
        onChange={(e) => setText(e.target.value)}
        aria-label={t(LABEL[prompt.kind])}
        spellCheck={false}
      />
      {error && <p className="err small">{error}</p>}
      <div className="settings-row">
        <button className="primary" disabled={text === prompt.text} onClick={() => save(text)}>
          {t("save")}
        </button>
        {text !== prompt.text && <button onClick={() => setText(prompt.text)}>{t("cancel")}</button>}
        {prompt.custom && <button onClick={() => save(null)}>{t("promptReset")}</button>}
      </div>
    </>
  );
}
