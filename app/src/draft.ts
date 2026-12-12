import { useEffect, useRef, useState } from "react";

/**
 * Text field over a stored value. While nothing is typed it shows the stored
 * value, also when that changes under the cursor (a fresh AI result). Typed
 * text is saved on blur, and when the field disappears with the edit in it.
 */
export function useDraft(stored: string, save: (text: string) => void) {
  const [draft, setDraft] = useState<string | null>(null);
  const latest = useRef({ draft, stored, save });
  latest.current = { draft, stored, save };

  const commit = () => {
    const { draft, stored, save } = latest.current;
    latest.current.draft = null; // a blur can be followed by the unmount
    if (draft !== null && draft.trim() !== stored) save(draft.trim());
  };
  useEffect(() => commit, []);

  return {
    value: draft ?? stored,
    onChange: (e: { target: { value: string } }) => setDraft(e.target.value),
    onBlur: () => {
      commit();
      setDraft(null);
    },
  };
}
