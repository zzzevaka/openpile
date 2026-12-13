import { useCallback, useEffect, useRef, useState } from "react";
import { api, Item, Profiles, Status, TagStat } from "./api";
import { Detail } from "./Detail";
import { useEvent } from "./events";
import { toMarkdown } from "./format";
import { hotkeyList, useHotkeys, withHotkey } from "./Hotkeys";
import { Key, t, useT } from "./i18n";
import { ArchiveIcon, CameraIcon, MicIcon, SearchIcon, TextIcon, TrashIcon } from "./icons";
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
  const [archive, setArchive] = useState(false);
  const [items, setItems] = useState<Item[]>([]);
  const [tags, setTags] = useState<TagStat[]>([]);
  const [profiles, setProfiles] = useState<Profiles | null>(null);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [permission, setPermission] = useState<string | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const [confirmClear, setConfirmClear] = useState(false);
  const hotkeys = useHotkeys();

  // Responses can arrive out of order (typing in search): only the latest request wins.
  const loadSeq = useRef(0);
  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    try {
      const [list, tagList, profileList] = await Promise.all([
        api.listItems(query || null, archive),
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
  }, [query, archive]);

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
    setArchive(false); // only what is on the stack reminds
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
    setArchive(false);
    setConfirmClear(false);
  }, [activeProfile]);

  const selected = items.find((i) => i.id === selectedId) ?? items[0] ?? null;

  const showArchive = (on: boolean) => {
    setItems([]); // not those of the other place for a moment
    setSelectedId(null);
    setQuery("");
    setShowSettings(false);
    setArchive(on);
  };

  /** Deletes or moves any item; if it was the open one, the selection goes to a neighbour. */
  const takeOut = async (id: string, change: () => Promise<void>) => {
    if (selected?.id === id) {
      const idx = items.findIndex((i) => i.id === id);
      const next = items[idx + 1] ?? items[idx - 1];
      setSelectedId(next?.id ?? null);
    }
    setItems((list) => list.filter((i) => i.id !== id));
    try {
      await change();
    } catch {
      load(); // show it again
    }
  };

  const removeItem = (id: string) => takeOut(id, () => api.deleteItem(id));
  const archiveItem = (it: Item) => takeOut(it.id, () => api.archiveItem(it.id, !it.archived));

  const clearStack = async () => {
    setConfirmClear(false);
    setSelectedId(null);
    if (activeProfile) await api.clearStack(activeProfile);
  };

  const copyMd = async () => {
    if (selected) await navigator.clipboard.writeText(toMarkdown(selected));
  };

  // Esc leaves what is on top. All other keys work system-wide, see main.rs.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      const target = e.target as HTMLElement;
      if (confirmClear) setConfirmClear(false);
      else if (["INPUT", "SELECT", "TEXTAREA"].includes(target.tagName)) target.blur();
      else if (showSettings) setShowSettings(false);
      else if (archive) showArchive(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [confirmClear, showSettings, archive]);

  return (
    <div className="app">
      <header className="top">
        <h1>{archive ? t("archive") : "Stack"}</h1>
        {profiles && <ProfileSwitch data={profiles} onManage={() => setShowSettings(true)} />}
        <div className="capture">
          <button className="icon-btn" onClick={() => api.showQuickAdd()} title={withHotkey(t("text"), hotkeys, "note")} aria-label={t("text")}>
            <TextIcon />
          </button>
          <button
            className="icon-btn"
            onClick={() => api.captureScreenshot()}
            title={withHotkey(t("screenshot"), hotkeys, "screenshot")}
            aria-label={t("screenshot")}
          >
            <CameraIcon />
          </button>
          <button
            className={"icon-btn" + (status?.recording_secs != null ? " rec" : "")}
            onClick={() => api.toggleRecording()}
            title={withHotkey(status?.recording_secs != null ? t("stopRecording") : t("recordVoice"), hotkeys, "voice")}
            aria-label={t("record")}
          >
            <MicIcon />
          </button>
        </div>
        <label className="search">
          <SearchIcon />
          <input
            type="search"
            placeholder={t("search")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
        <button
          className={"icon-btn" + (archive ? " on" : "")}
          onClick={() => showArchive(!archive)}
          aria-pressed={archive}
          title={t("openArchive")}
          aria-label={t("openArchive")}
        >
          <ArchiveIcon />
        </button>
        <button
          className="clear-btn"
          disabled={archive || !items.length}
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

      {status && <ModelSetup status={status} onDone={loadStatus} onSettings={() => setShowSettings(true)} />}

      <div className="cols">
        <div className="list" role="listbox" aria-label={t("items")}>
          {items.length === 0 && (
            <div className="empty">
              {query ? t("nothingFound") : archive ? t("emptyArchive") : `${t("emptyStack")} ${hotkeyList(hotkeys)}`}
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
              onArchive={() => archiveItem(it)}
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
              onArchive={() => archiveItem(selected)}
              onDelete={() => removeItem(selected.id)}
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
