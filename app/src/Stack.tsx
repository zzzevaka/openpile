import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AudioPlayer } from "./AudioPlayer";
import { api, fileUrl, Item, Language, Profiles, Status, TagStat, thumbUrl } from "./api";
import { displayTitle, fmtSecs, kindLabel, timeLabel, toMarkdown } from "./format";
import { BellIcon, CameraIcon, CheckIcon, CopyIcon, MicIcon, SearchIcon, TextIcon, TrashIcon } from "./icons";
import { ReminderEditor, ReminderLine, reminderLabel } from "./Reminder";
import { Models } from "./Models";
import { ModelSetup } from "./ModelSetup";
import { ProfileSettings, ProfileSwitch } from "./Profiles";
import { errorText, LANG_NAMES, LANGS, t, useT } from "./i18n";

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
        api.listItems({ query: query || undefined }),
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

  const loadStatus = useCallback(async () => setStatus(await api.status()), []);

  useEffect(() => {
    load();
  }, [load]);

  useEffect(() => {
    loadStatus();
    const subs = [
      listen("items-changed", () => load()),
      listen("profiles-changed", () => load()),
      listen("status-changed", () => loadStatus()),
      listen<string>("permission-needed", (e) => setPermission(e.payload)),
      listen("open-settings", () => setShowSettings(true)),
    ];
    const timer = setInterval(loadStatus, showSettings ? 1500 : 5000);
    return () => {
      clearInterval(timer);
      subs.forEach((p) => p.then((f) => f()));
    };
  }, [load, loadStatus, showSettings]);

  // Clicked notification: its item, which may be in another profile. Asked for
  // also on start, since a click can be what launched the app.
  const openItem = useRef<string | null>(null);
  useEffect(() => {
    const take = async () => {
      const id = await api.takeOpenItem();
      if (!id) return;
      openItem.current = id;
      setSelectedId(id);
      setQuery("");
      setShowSettings(false);
    };
    take();
    const sub = listen("open-item", take);
    return () => {
      sub.then((f) => f());
    };
  }, []);

  // Another profile: nothing of the previous view carries over.
  const activeProfile = profiles?.active;
  useEffect(() => {
    setSelectedId(openItem.current);
    openItem.current = null;
    setQuery("");
    setConfirmClear(false);
  }, [activeProfile]);

  const visible = items;

  const selected = visible.find((i) => i.id === selectedId) ?? visible[0] ?? null;

  const move = (delta: number) => {
    if (!visible.length) return;
    const idx = selected ? visible.findIndex((i) => i.id === selected.id) : -1;
    const next = visible[Math.max(0, Math.min(visible.length - 1, idx + delta))];
    setSelectedId(next.id);
    document.getElementById(`row-${next.id}`)?.scrollIntoView({ block: "nearest" });
  };

  /** Deletes any item; if it was the open one, the selection moves to a neighbour. */
  const removeItem = async (id: string) => {
    if (selected?.id === id) {
      const idx = visible.findIndex((i) => i.id === id);
      const next = visible[idx + 1] ?? visible[idx - 1];
      setSelectedId(next?.id ?? null);
    }
    setItems((list) => list.filter((i) => i.id !== id));
    await api.deleteItem(id);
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
          {permission === "screen"
            ? t("permScreen")
            : permission === "no-input"
              ? t("permNoInput")
              : permission === "notifications"
                ? t("permNotifications")
                : t("permMic")}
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
          {visible.length === 0 && (
            <div className="empty">
              {query ? t("nothingFound") : t("emptyStack")}
            </div>
          )}
          {visible.map((it) => (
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

        <section className="detail" aria-label={t("card")}>
          {showSettings && status ? (
            <SettingsPanel status={status} profiles={profiles} onClose={() => setShowSettings(false)} />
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

function Row({
  item,
  active,
  onClick,
  onDelete,
}: {
  item: Item;
  active: boolean;
  onClick: () => void;
  onDelete: () => void;
}) {
  const processing = item.job_status === "pending" || item.job_status === "running";
  return (
    <div
      id={`row-${item.id}`}
      role="option"
      aria-selected={active}
      className={"row" + (active ? " active" : "")}
      onClick={onClick}
    >
      <Thumb item={item} />
      <div className="row-body">
        <div className={"row-title" + (item.title_source === "placeholder" ? " muted" : "")}>{displayTitle(item)}</div>
        {processing ? (
          <div className="row-status working">
            <span className="dot amber" />
            {item.job_status === "pending" ? t("queued") : item.kind === "audio" ? t("transcribing") : t("processing")}
          </div>
        ) : item.job_status === "failed" ? (
          <div className="row-status failed">{t("failed", { error: errorText(item.job_error) })}</div>
        ) : (
          item.description && <div className="row-desc">{item.description}</div>
        )}
        <div className="row-meta">
          {item.tags.map((tag) => (
            <span key={tag.id} className="chip">{tag.name}</span>
          ))}
          <span>{kindLabel(item.kind)} · {timeLabel(item.created_at)}</span>
          {item.reminder?.next_at && (
            <span className="row-reminder">
              <BellIcon size={11} /> {reminderLabel(item.reminder)}
            </span>
          )}
        </div>
      </div>
      <button
        className="row-del"
        title={t("delete")}
        aria-label={t("deleteItem")}
        onClick={(e) => {
          e.stopPropagation();
          onDelete();
        }}
      >
        <TrashIcon />
      </button>
    </div>
  );
}

function Thumb({ item }: { item: Item }) {
  if (item.kind === "screenshot" && item.attachment_path) {
    return <img className="thumb" src={thumbUrl(item.attachment_path)} alt="" onError={(e) => ((e.target as HTMLImageElement).src = fileUrl(item.attachment_path!))} />;
  }
  return <div className="thumb icon" aria-hidden="true">{item.kind === "audio" ? <MicIcon /> : "Aa"}</div>;
}

function Detail({
  item,
  allTags,
  tagInputRef,
  onDelete,
  onCopy,
}: {
  item: Item;
  allTags: TagStat[];
  tagInputRef: React.RefObject<HTMLInputElement | null>;
  onDelete: () => void;
  onCopy: () => void;
}) {
  const [title, setTitle] = useState(item.title);
  const [desc, setDesc] = useState(item.description);
  const [tagText, setTagText] = useState("");
  const [copied, setCopied] = useState(false);
  const [editReminder, setEditReminder] = useState(false);
  // Fresh AI results arrive while the card is open; never overwrite a field being edited.
  const [editing, setEditing] = useState<"title" | "desc" | null>(null);
  useEffect(() => {
    if (editing !== "title") setTitle(item.title);
  }, [item.title, editing]);
  useEffect(() => {
    if (editing !== "desc") setDesc(item.description);
  }, [item.description, editing]);

  const saveTitle = () => {
    setEditing(null);
    if (!title.trim()) setTitle(item.title);
    else if (title.trim() !== item.title) api.setField(item.id, "title", title.trim());
  };
  const saveDesc = () => {
    setEditing(null);
    if (desc.trim() !== item.description) api.setField(item.id, "description", desc.trim());
  };
  const addTag = async (name: string) => {
    if (!name.trim()) return;
    await api.addTag(item.id, name);
    setTagText("");
  };
  const existingNames = new Set(allTags.map((tag) => tag.name.toLowerCase()));
  const processing = item.job_status === "pending" || item.job_status === "running";
  const noSpeech = item.kind === "audio" && item.job_status === "completed" && !item.transcript;

  return (
    <div className="detail-inner">
      <div className="d-fields">
        <div className="d-head">
          <textarea
            className="d-title"
            rows={1}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
            onFocus={() => setEditing("title")}
            onBlur={saveTitle}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault();
                (e.target as HTMLTextAreaElement).blur();
              }
            }}
            placeholder={displayTitle(item)}
            aria-label={t("title")}
          />
          <button
            className={"icon-btn" + (editReminder ? " on" : "")}
            onClick={() => setEditReminder((v) => !v)}
            title={t("remindMe")}
            aria-label={t("remindMe")}
            aria-expanded={editReminder}
          >
            <BellIcon />
          </button>
          <button
            className={"icon-btn" + (copied ? " done" : "")}
            onClick={() => {
              onCopy();
              setCopied(true);
              setTimeout(() => setCopied(false), 1200);
            }}
            title={copied ? t("copied") : t("copyMdHint")}
            aria-label={t("copyMd")}
          >
            {copied ? <CheckIcon /> : <CopyIcon />}
          </button>
          <button className="icon-btn danger-icon" onClick={onDelete} title={t("deleteHint")} aria-label={t("delete")}>
            <TrashIcon />
          </button>
        </div>
        {editReminder ? (
          <ReminderEditor item={item} onClose={() => setEditReminder(false)} />
        ) : (
          item.reminder && <ReminderLine reminder={item.reminder} onClick={() => setEditReminder(true)} />
        )}
        {item.title_source === "user" && (
          <button className="link small" onClick={() => api.setField(item.id, "title", null)}>
            {t("resetAi")}
          </button>
        )}
        <textarea
          className="d-desc"
          rows={3}
          value={desc}
          placeholder={processing ? t("descWaiting") : noSpeech ? t("noSpeech") : t("description")}
          onChange={(e) => setDesc(e.target.value)}
          onFocus={() => setEditing("desc")}
          onBlur={saveDesc}
          aria-label={t("description")}
        />
        {item.description_source === "user" && (
          <button className="link" onClick={() => api.setField(item.id, "description", null)}>
            {t("resetDesc")}
          </button>
        )}
      </div>

      <div className="d-tags">
        <div className="label">{t("tags")}</div>
        <div className="tag-row">
          {item.tags.map((tag) => (
            <span key={tag.id} className="tag">
              {tag.name}
              <button aria-label={t("removeTag", { name: tag.name })} onClick={() => api.removeTag(item.id, tag.id)}>×</button>
            </span>
          ))}
          <input
            ref={tagInputRef}
            className="tag-input"
            list="all-tags"
            placeholder={t("addTag")}
            value={tagText}
            onChange={(e) => setTagText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault();
                addTag(tagText);
              } else if (e.key === "Backspace" && !tagText && item.tags.length) {
                api.removeTag(item.id, item.tags[item.tags.length - 1].id);
              }
            }}
          />
          <datalist id="all-tags">
            {allTags.map((tag) => (
              <option key={tag.id} value={tag.name} />
            ))}
          </datalist>
        </div>
        {item.suggested_tags.length > 0 && (
          <div className="tag-row small muted">
            {t("suggested")}
            {item.suggested_tags.map((s) => {
              const isNew = !existingNames.has(s.toLowerCase());
              return (
                <button key={s} className={"suggest" + (isNew ? " new" : "")} onClick={() => addTag(s)}>
                  + {s}
                  {isNew && t("newTag")}
                </button>
              );
            })}
          </div>
        )}
      </div>

      {item.kind === "screenshot" && item.content_text && (
        <div>
          <div className="label">{t("comment")}</div>
          <p className="pre">{item.content_text}</p>
        </div>
      )}

      <Original item={item} />

      {item.transcript && (
        <details open className="d-more">
          <summary>{t("transcript")}</summary>
          <p className="pre">{item.transcript}</p>
        </details>
      )}
      {item.image_text && (
        <details className="d-more">
          <summary>{t("screenText")}</summary>
          <p className="pre">{item.image_text}</p>
        </details>
      )}

    </div>
  );
}

function Original({ item }: { item: Item }) {
  if (item.kind === "screenshot" && item.attachment_path)
    return (
      <figure className="orig">
        <img src={fileUrl(item.attachment_path)} alt={t("screenshot")} />
      </figure>
    );
  if (item.kind === "audio" && item.attachment_path)
    return (
      <figure className="orig audio">
        <AudioPlayer src={fileUrl(item.attachment_path)} />
      </figure>
    );
  if (item.content_text)
    return (
      <figure className="orig text">
        <p className="pre">{item.content_text}</p>
      </figure>
    );
  return null;
}

function SettingsPanel({ status, profiles, onClose }: { status: Status; profiles: Profiles | null; onClose: () => void }) {
  return (
    <div className="detail-inner">
      <div className="d-actions">
        <h2 className="h2">{t("settings")}</h2>
        <div className="grow" />
        <button onClick={onClose}>{t("close")}</button>
      </div>
      <LanguagePicker />
      {profiles && (
        <>
          <h3 className="h3">{t("profiles")}</h3>
          <ProfileSettings data={profiles} />
        </>
      )}
      <h3 className="h3">{t("models")}</h3>
      <Models screenshots={status.process_screenshots} audio={status.process_audio} />
      <table className="models">
        <thead>
          <tr>
            <th>{t("process")}</th>
            <th>{t("model")}</th>
            <th>{t("state")}</th>
            <th>{t("idle")}</th>
          </tr>
        </thead>
        <tbody>
          {status.runtimes.filter((r) => status.process_audio || r.name !== "whisper-server").map((r) => (
            <tr key={r.name}>
              <td>
                <code>{r.name}</code>
                {!r.binary && <div className="err small">{t("noBinary")}</div>}
              </td>
              <td>
                {r.model}
                {!r.model_present && <div className="err small">{t("noModelFile")}</div>}
              </td>
              <td>
                <span className={"dot " + (r.state === "running" ? "green" : r.state === "starting" ? "amber" : "gray")} />{" "}
                {r.state === "running" ? t("running", { pid: r.pid ?? "…" }) : r.state === "starting" ? t("loading") : t("unloaded")}
                {r.last_error && <div className="err small">{r.last_error}</div>}
              </td>
              <td>{r.idle_secs != null ? fmtSecs(r.idle_secs) : "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="settings-row">
        <button onClick={() => api.stopRuntimes()}>{t("unloadNow")}</button>
      </div>
      <div className="settings-row">
        <span>
          {t("screenRec")}{" "}
          {status.screen_permission ? <b className="ok">{t("allowed")}</b> : <b className="err">{t("denied")}</b>}
        </span>
        {!status.screen_permission && <button onClick={() => api.openPermissionSettings("screen")}>{t("openSettings")}</button>}
      </div>
      <div className="settings-row">
        <span className="muted small">{t("data", { dir: status.data_dir })}</span>
        <button onClick={() => api.revealDataDir()}>{t("showInFinder")}</button>
      </div>
      <h3 className="h3">{t("keys")}</h3>
      <dl className="hotkeys">
        <dt>Ctrl+Option+Space</dt><dd>{t("kOpen")}</dd>
        <dt>Ctrl+Option+T</dt><dd>{t("kNote")}</dd>
        <dt>Ctrl+Option+S</dt><dd>{t("kShot")}</dd>
        <dt>Ctrl+Option+R</dt><dd>{t("kVoice")}</dd>
        <dt>{t("kSelectKeys")}</dt><dd>{t("kSelect")}</dd>
        <dt>T</dt><dd>{t("kTags")}</dd>
        <dt>⌘C</dt><dd>{t("kCopy")}</dd>
        <dt>⌘⌫</dt><dd>{t("kDelete")}</dd>
        <dt>⌘F</dt><dd>{t("kSearch")}</dd>
        <dt>⌘,</dt><dd>{t("kSettings")}</dd>
      </dl>
    </div>
  );
}

/** "System" or a fixed language; the backend tells every window about the change. */
function LanguagePicker() {
  const [lang, setLanguage] = useState<Language | null>(null);
  useEffect(() => {
    api.getLanguage().then((l) => l && setLanguage(l));
  }, []);
  if (!lang) return null;
  return (
    <div className="settings-row">
      <label>
        {t("language")}{" "}
        <select
          value={lang.setting}
          onChange={(e) => {
            const setting = e.target.value;
            setLanguage({ ...lang, setting });
            api.setLanguage(setting);
          }}
        >
          <option value="system">{t("systemLang", { name: LANG_NAMES[lang.system] })}</option>
          {LANGS.map((l) => (
            <option key={l} value={l}>
              {LANG_NAMES[l]}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
