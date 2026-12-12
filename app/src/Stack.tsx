import { useCallback, useEffect, useRef, useState } from "react";
import { api, Item, Profiles, Status, TagStat } from "./api";
import { Detail } from "./Detail";
import { useEvent } from "./events";
import { toMarkdown } from "./format";
import { Key, t, useT } from "./i18n";
import { CameraIcon, MicIcon, SearchIcon, TextIcon, TrashIcon } from "./icons";
import { ModelSetup } from "./ModelSetup";
import { ProfileSwitch } from "./Profiles";
import { Row } from "./Row";
import { Settings } from "./Settings";

/** Banner text for the payload of "permission-needed". */
const PERMISSION_TEXT: Record<string, Key> = {
  screen: "permScreen",
  microphone: "permMic",
  "no-input": "permNoInput",
  notifications: "permNotifications",
};

/** One stack of captures, newest first: list on the left, card on the right. */
export function Stack() {
  // Re-renders the whole tree on a language change; children just call t().
  useT();
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<Item[]>([]);
  const [tags, setTags] = useState<TagStat[]>([]);
  const [profiles, setProfiles] = useState<Profiles | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [permission, setPermission] = useState<string | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const tagInputRef = useRef<HTMLInputElement>(null);

  // Responses can arrive out of order (typing in search): only the latest request wins.
  const loadSeq = useRef(0);
  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    try {
      const [list, tagList, profileList] = await Promise.all([
        api.listItems(query || null),
        api.listTags(),
        api.listProfiles(),
      ]);
      if (seq !== loadSeq.current) return;
      setItems(list);
      setTags(tagList);
      setProfiles(profileList ?? null);
    } catch (e) {
      console.error("load failed", e);
    }
  }, [query]);

  const loadStatus = useCallback(async () => {
    try {
      setStatus(await api.status());
    } catch (e) {
      console.error("status failed", e);
    }
  }, []);

  useEffect(() => {
    load();
  }, [load]);

  useEvent("items-changed", load);
  useEvent("profiles-changed", load);
  useEvent("status-changed", loadStatus);
  useEvent("models-changed", loadStatus);
  useEvent("permission-needed", setPermission);
  useEvent("open-settings", () => setShowSettings(true));

  useEffect(() => {
    loadStatus();
    // Permissions and files can change while the window is in the background.
    window.addEventListener("focus", loadStatus);
    return () => window.removeEventListener("focus", loadStatus);
  }, [loadStatus]);

  // Only Settings shows what changes without an event: model state and idle time.
  useEffect(() => {
    if (!showSettings) return;
    const timer = setInterval(loadStatus, 1500);
    return () => clearInterval(timer);
  }, [showSettings, loadStatus]);

  // Clicked notification: its item, which may be in another profile. Asked for
  // also on start, since a click can be what launched the app.
  const openItem = useRef<string | null>(null);
  const takeOpenItem = async () => {
    const id = await api.takeOpenItem();
    if (!id) return;
    openItem.current = id;
    setSelectedId(id);
    setQuery("");
    setShowSettings(false);
  };
  useEvent("open-item", takeOpenItem);
  useEffect(() => {
    takeOpenItem();
  }, []);

  // Another profile: nothing of the previous view carries over.
  const activeProfile = profiles?.active;
  useEffect(() => {
    setSelectedId(openItem.current);
    openItem.current = null;
    setQuery("");
    setConfirmClear(false);
  }, [activeProfile]);

  const selected = items.find((i) => i.id === selectedId) ?? items[0] ?? null;

  const move = (delta: number) => {
    if (!items.length) return;
    const idx = selected ? items.findIndex((i) => i.id === selected.id) : -1;
    const next = items[Math.max(0, Math.min(items.length - 1, idx + delta))];
    setSelectedId(next.id);
    document.getElementById(`row-${next.id}`)?.scrollIntoView({ block: "nearest" });
  };

  /** Deletes any item; if it was the open one, the selection moves to a neighbour. */
  const removeItem = async (id: string) => {
    if (selected?.id === id) {
      const idx = items.findIndex((i) => i.id === id);
      const next = items[idx + 1] ?? items[idx - 1];
      setSelectedId(next?.id ?? null);
    }
    setItems((list) => list.filter((i) => i.id !== id));
    try {
      await api.deleteItem(id);
    } catch {
      load(); // show it again
    }
  };

  const remove = async () => {
    if (selected) await removeItem(selected.id);
  };

  const clearStack = async () => {
    setConfirmClear(false);
    setSelectedId(null);
    if (activeProfile) await api.clearStack(activeProfile);
  };

  const copyMd = async () => {
    if (selected) await navigator.clipboard.writeText(toMarkdown(selected));
  };

  // Keyboard-first triage.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (confirmClear) {
        // The dialog is modal: no triage keys behind it.
        if (e.key === "Escape") setConfirmClear(false);
        return;
      }
      const target = e.target as HTMLElement;
      const typing = target.tagName === "INPUT" || target.tagName === "SELECT" || target.tagName === "TEXTAREA";
      // e.code, not e.key: shortcuts must work with the Russian layout too.
      if (e.metaKey && e.code === "Comma") {
        e.preventDefault();
        setShowSettings((v) => !v);
        return;
      }
      if (e.metaKey && e.code === "KeyF") {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (typing) {
        if (e.key === "Escape") target.blur();
        return;
      }
      if (e.key === "Escape" && showSettings) {
        setShowSettings(false);
        return;
      }
      if (e.key === "ArrowDown" || e.code === "KeyJ") {
        e.preventDefault();
        move(1);
      } else if (e.key === "ArrowUp" || e.code === "KeyK") {
        e.preventDefault();
        move(-1);
      } else if (e.code === "KeyT" && !e.metaKey) {
        e.preventDefault();
        tagInputRef.current?.focus();
      } else if (e.metaKey && e.key === "Backspace") {
        e.preventDefault();
        remove();
      } else if (e.metaKey && e.code === "KeyC" && !window.getSelection()?.toString()) {
        e.preventDefault();
        copyMd();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <div className="app">
      <header className="top">
        <h1>Stack</h1>
        {profiles && <ProfileSwitch data={profiles} onManage={() => setShowSettings(true)} />}
        <div className="capture">
          <button className="icon-btn" onClick={() => api.showQuickAdd()} title={t("textHint")} aria-label={t("text")}>
            <TextIcon />
          </button>
          <button
            className="icon-btn"
            onClick={() => api.captureScreenshot()}
            title={t("screenshotHint")}
            aria-label={t("screenshot")}
          >
            <CameraIcon />
          </button>
          <button
            className={"icon-btn" + (status?.recording_secs != null ? " rec" : "")}
            onClick={() => api.toggleRecording()}
            title={status?.recording_secs != null ? t("stopHint") : t("recordHint")}
            aria-label={t("record")}
          >
            <MicIcon />
          </button>
        </div>
        <label className="search">
          <SearchIcon />
          <input
            ref={searchRef}
            type="search"
            placeholder={t("search")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <span className="muted small">⌘F</span>
        </label>
        <button
          className="clear-btn"
          disabled={!items.length}
          onClick={() => setConfirmClear(true)}
        >
          <TrashIcon />
          {t("clearStack")}
        </button>
      </header>

      {permission && (
        <div className="banner">
          {t(PERMISSION_TEXT[permission] ?? "permMic")}
          {permission !== "no-input" && (
            <button onClick={() => api.openPermissionSettings(permission)}>
              {t("openSettings")}
            </button>
          )}
          {permission === "screen" && <button onClick={() => api.restartApp()}>{t("restart")}</button>}
          <button className="ghost" onClick={() => setPermission(null)} aria-label={t("close")}>
            ×
          </button>
        </div>
      )}

      {status && <ModelSetup status={status} onDone={loadStatus} />}

      <div className="cols">
        <div className="list" role="listbox" aria-label={t("items")}>
          {items.length === 0 && (
            <div className="empty">
              {query ? t("nothingFound") : t("emptyStack")}
            </div>
          )}
          {items.map((it) => (
            <Row
              key={it.id}
              item={it}
              active={selected?.id === it.id}
              onClick={() => {
                setSelectedId(it.id);
                setShowSettings(false);
              }}
              onDelete={() => removeItem(it.id)}
            />
          ))}
        </div>

        <section
          className="detail"
          aria-label={t("card")}
          // A card in use stays open: without a selection a new capture would replace it.
          onFocusCapture={() => !showSettings && selected && setSelectedId(selected.id)}
        >
          {showSettings && status ? (
            <Settings status={status} profiles={profiles} onClose={() => setShowSettings(false)} />
          ) : selected ? (
            <Detail
              key={selected.id}
              item={selected}
              allTags={tags}
              tagInputRef={tagInputRef}
              onDelete={remove}
              onCopy={copyMd}
            />
          ) : (
            <div className="empty">{t("selectItem")}</div>
          )}
        </section>
      </div>

      {confirmClear && (
        <div className="overlay" onClick={() => setConfirmClear(false)}>
          <div className="dialog" role="alertdialog" aria-labelledby="clear-title" onClick={(e) => e.stopPropagation()}>
            <h2 className="h2" id="clear-title">{t("clearTitle")}</h2>
            <p>{t("clearText", { name: profiles?.profiles.find((p) => p.id === activeProfile)?.name ?? "" })}</p>
            <div className="dialog-actions">
              <button autoFocus onClick={() => setConfirmClear(false)}>{t("cancel")}</button>
              <button className="danger" onClick={clearStack}>{t("clearConfirm")}</button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
