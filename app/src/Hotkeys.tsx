import { useCallback, useEffect, useState } from "react";
import { api, Hotkey, HotkeyAction } from "./api";
import { useEvent } from "./events";
import { errorText, Key, t } from "./i18n";

const LABEL: Record<HotkeyAction, Key> = { stack: "kOpen", note: "kNote", screenshot: "kShot", voice: "kVoice" };
const MODIFIERS: Record<string, string> = { control: "Ctrl", alt: "Option", shift: "Shift", super: "Cmd" };
const KEYS: Record<string, string> = {
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backslash: "\\",
  Backquote: "`",
};

/** "control+alt+KeyT" → "Ctrl+Option+T". */
export function hotkeyLabel(keys: string): string {
  return keys
    .split("+")
    .map((k) => MODIFIERS[k.toLowerCase()] ?? KEYS[k] ?? k.replace(/^(Key|Digit)/, ""))
    .join("+");
}

/** The combination of a key press, or null while only modifiers are down. */
export function pressedKeys(e: Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): string | null {
  if (/^(Control|Alt|Shift|Meta|OS)(Left|Right)?$|^(CapsLock|Fn)?$/.test(e.code)) return null;
  const mods = [e.ctrlKey && "control", e.altKey && "alt", e.shiftKey && "shift", e.metaKey && "super"];
  return [...mods.filter(Boolean), e.code].join("+");
}

export function useHotkeys(): Hotkey[] {
  const [hotkeys, setHotkeys] = useState<Hotkey[]>([]);
  const load = useCallback(async () => setHotkeys((await api.hotkeys()) ?? []), []);
  useEffect(() => {
    load();
  }, [load]);
  useEvent("hotkeys-changed", load);
  return hotkeys;
}

/** "Text · Ctrl+Option+T", or only the text if the hotkey is off. */
export function withHotkey(text: string, hotkeys: Hotkey[], action: HotkeyAction): string {
  const keys = hotkeys.find((h) => h.action === action)?.keys;
  return keys ? `${text} · ${hotkeyLabel(keys)}` : text;
}

/** "Ctrl+Option+T: note, …" of the hotkeys that add something. */
export function hotkeyList(hotkeys: Hotkey[]): string {
  return hotkeys
    .filter((h) => h.keys && h.action !== "stack")
    .map((h) => `${hotkeyLabel(h.keys!)}: ${t(LABEL[h.action])}`)
    .join(", ");
}

export function HotkeySettings() {
  const hotkeys = useHotkeys();
  const [recording, setRecording] = useState<HotkeyAction | null>(null);
  const [error, setError] = useState<string | null>(null);

  const start = (action: HotkeyAction) => {
    setError(null);
    setRecording(action);
    api.listenHotkeys(false);
  };
  const stop = () => {
    setRecording(null);
    api.listenHotkeys(true);
  };
  // Settings can close in the middle of it.
  useEffect(() => {
    if (recording) return () => void api.listenHotkeys(true);
  }, [recording]);

  const save = async (action: HotkeyAction, keys: string | null) => {
    try {
      await api.setHotkey(action, keys);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
    stop();
  };

  const onKey = (e: React.KeyboardEvent, action: HotkeyAction) => {
    if (recording !== action) return;
    e.preventDefault();
    e.stopPropagation();
    const plain = !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey;
    if (plain && e.key === "Escape") return stop();
    if (plain && (e.key === "Backspace" || e.key === "Delete")) return void save(action, null);
    const keys = pressedKeys(e.nativeEvent);
    if (keys) save(action, keys);
  };

  return (
    <>
      <div className="hotkeys">
        {hotkeys.map((h) => (
          <div className="hotkey" key={h.action}>
            <span>{t(LABEL[h.action])}</span>
            <button
              className={recording === h.action ? "recording" : undefined}
              aria-label={`${t(LABEL[h.action])}: ${h.keys ? hotkeyLabel(h.keys) : t("hotkeyOff")}`}
              onClick={(e) => {
                e.currentTarget.focus(); // WebKit does not focus a clicked button
                if (recording !== h.action) start(h.action);
              }}
              onKeyDown={(e) => onKey(e, h.action)}
              onBlur={() => recording === h.action && stop()}
            >
              {recording === h.action ? t("hotkeyPress") : h.keys ? hotkeyLabel(h.keys) : t("hotkeyOff")}
            </button>
          </div>
        ))}
      </div>
      {recording && <p className="muted small">{t("hotkeyHelp")}</p>}
      {error && <p className="err small">{error}</p>}
      {hotkeys.some((h) => h.keys !== h.default) && (
        <div className="settings-row">
          <button onClick={() => api.resetHotkeys().then(() => setError(null), (e) => setError(errorText(e)))}>{t("hotkeyReset")}</button>
        </div>
      )}
    </>
  );
}
