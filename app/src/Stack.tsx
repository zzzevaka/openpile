import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, fileUrl, Item, Status, TagStat, thumbUrl } from "./api";
import { fmtSecs, kindLabel, timeLabel, toMarkdown } from "./format";

/** One stack of captures, newest first: list on the left, card on the right. */
export function Stack() {
  const [query, setQuery] = useState("");
  const [items, setItems] = useState<Item[]>([]);
  const [tags, setTags] = useState<TagStat[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [permission, setPermission] = useState<string | null>(null);
  const [showSettings, setShowSettings] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const tagInputRef = useRef<HTMLInputElement>(null);

  // Responses can arrive out of order (typing in search): only the latest request wins.
  const loadSeq = useRef(0);
  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    try {
      const [list, tagList] = await Promise.all([
        api.listItems({ query: query || undefined }),
        api.listTags(),
      ]);
      if (seq !== loadSeq.current) return;
      setItems(list);
      setTags(tagList);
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
      listen("status-changed", () => loadStatus()),
      listen<string>("permission-needed", (e) => setPermission(e.payload)),
      listen("open-settings", () => setShowSettings(true)),
    ];
    const t = setInterval(loadStatus, showSettings ? 1500 : 5000);
    return () => {
      clearInterval(t);
      subs.forEach((p) => p.then((f) => f()));
    };
  }, [load, loadStatus, showSettings]);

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

  const copyMd = async () => {
    if (selected) await navigator.clipboard.writeText(toMarkdown(selected));
  };

  // Keyboard-first triage.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement;
      const typing = target.tagName === "INPUT" || target.tagName === "TEXTAREA";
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
        <div className="capture">
          <button className="icon-btn" onClick={() => api.showQuickAdd()} title="Текст · Ctrl+Option+T" aria-label="Текст">
            <TextIcon />
          </button>
          <button
            className="icon-btn"
            onClick={() => api.captureScreenshot()}
            title="Скриншот · Ctrl+Option+S"
            aria-label="Скриншот"
          >
            <CameraIcon />
          </button>
          <button
            className={"icon-btn" + (status?.recording_secs != null ? " rec" : "")}
            onClick={() => api.toggleRecording()}
            title={status?.recording_secs != null ? "Остановить запись · Ctrl+Option+R" : "Запись голоса · Ctrl+Option+R"}
            aria-label="Запись"
          >
            <MicIcon />
          </button>
        </div>
        <label className="search">
          <SearchIcon />
          <input
            ref={searchRef}
            type="search"
            placeholder="Поиск"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
          <span className="muted small">⌘F</span>
        </label>
      </header>

      {permission && (
        <div className="banner">
          {permission === "screen"
            ? "Нет доступа к записи экрана: без него снимок содержит только обои. Включите putonstack в System Settings → Privacy & Security → Screen & System Audio Recording, затем перезапустите приложение."
            : permission === "no-input"
              ? "Не найден микрофон: подключите устройство ввода или выберите его в System Settings → Sound → Input."
              : "Нет доступа к микрофону. Включите putonstack в System Settings → Privacy & Security → Microphone."}
          {permission !== "no-input" && (
            <button onClick={() => api.openPermissionSettings(permission === "screen" ? "screen" : "microphone")}>
              Открыть настройки
            </button>
          )}
          {permission === "screen" && <button onClick={() => api.restartApp()}>Перезапустить</button>}
          <button className="ghost" onClick={() => setPermission(null)} aria-label="Закрыть">
            ×
          </button>
        </div>
      )}

      <div className="cols">

        <div className="side-col">
        <div className="list" role="listbox" aria-label="Записи">
          {visible.length === 0 && (
            <div className="empty">
              {query ? "Ничего не найдено" : "Пусто. Ctrl+Option+T — заметка, Ctrl+Option+S — скриншот, Ctrl+Option+R — голос."}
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
        <button
          className={"settings-link" + (showSettings ? " active" : "")}
          onClick={() => setShowSettings((v) => !v)}
          title="⌘,"
        >
          <GearIcon /> Настройки
          {status?.runtimes.some((r) => r.last_error || !r.binary || !r.model_present) && <span className="dot red" />}
        </button>
        </div>

        <section className="detail" aria-label="Карточка записи">
          {showSettings && status ? (
            <SettingsPanel status={status} onClose={() => setShowSettings(false)} />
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
            <div className="empty">Выберите запись</div>
          )}
        </section>
      </div>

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
        <div className={"row-title" + (item.title_source === "placeholder" ? " muted" : "")}>{item.title}</div>
        {processing ? (
          <div className="row-status working">
            <span className="dot amber" />
            {item.job_status === "pending" ? "В очереди…" : item.kind === "audio" ? "Расшифровка…" : "Обработка…"}
          </div>
        ) : item.job_status === "failed" ? (
          <div className="row-status failed">Не удалось обработать: {item.job_error}</div>
        ) : (
          item.description && <div className="row-desc">{item.description}</div>
        )}
        <div className="row-meta">
          {item.tags.map((t) => (
            <span key={t.id} className="chip">{t.name}</span>
          ))}
          <span>· {kindLabel(item.kind)} · {timeLabel(item.created_at)}</span>
        </div>
      </div>
      <button
        className="row-del"
        title="Удалить"
        aria-label="Удалить запись"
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
  const existingNames = new Set(allTags.map((t) => t.name.toLowerCase()));
  const processing = item.job_status === "pending" || item.job_status === "running";

  return (
    <div className="detail-inner">
      <div className="d-actions">
        <span className="muted small">
          {kindLabel(item.kind)} · {new Date(item.created_at).toLocaleString("ru-RU", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" })}
          {item.updated_at - item.created_at > 2000 && ` · изменено ${timeLabel(item.updated_at)}`}
        </span>
        <div className="grow" />
        <button
          className={"icon-btn" + (copied ? " done" : "")}
          onClick={() => {
            onCopy();
            setCopied(true);
            setTimeout(() => setCopied(false), 1200);
          }}
          title={copied ? "Скопировано" : "Копировать как Markdown · ⌘C"}
          aria-label="Копировать как Markdown"
        >
          {copied ? <CheckIcon /> : <CopyIcon />}
        </button>
        <button className="icon-btn danger-icon" onClick={onDelete} title="Удалить · ⌘⌫" aria-label="Удалить">
          <TrashIcon />
        </button>
      </div>

      <div className="d-fields">
        <SourceBadge
          source={item.title_source}
          processing={processing}
          onReset={() => api.setField(item.id, "title", null)}
        />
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
          aria-label="Заголовок"
        />
        <textarea
          className="d-desc"
          rows={3}
          value={desc}
          placeholder={processing ? "AI готовит описание…" : "Описание"}
          onChange={(e) => setDesc(e.target.value)}
          onFocus={() => setEditing("desc")}
          onBlur={saveDesc}
          aria-label="Описание"
        />
        {item.description_source === "user" && (
          <button className="link" onClick={() => api.setField(item.id, "description", null)}>
            Вернуть описание AI
          </button>
        )}
      </div>

      <div className="d-tags">
        <div className="label">Теги</div>
        <div className="tag-row">
          {item.tags.map((t) => (
            <span key={t.id} className="tag">
              {t.name}
              <button aria-label={`Снять тег ${t.name}`} onClick={() => api.removeTag(item.id, t.id)}>×</button>
            </span>
          ))}
          <input
            ref={tagInputRef}
            className="tag-input"
            list="all-tags"
            placeholder="+ тег (T)"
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
            {allTags.map((t) => (
              <option key={t.id} value={t.name} />
            ))}
          </datalist>
        </div>
        {item.suggested_tags.length > 0 && (
          <div className="tag-row small muted">
            Предложено AI:
            {item.suggested_tags.map((s) => {
              const isNew = !existingNames.has(s.toLowerCase());
              return (
                <button key={s} className={"suggest" + (isNew ? " new" : "")} onClick={() => addTag(s)}>
                  + {s}
                  {isNew && " (новый)"}
                </button>
              );
            })}
          </div>
        )}
      </div>

      <Original item={item} />

      {item.transcript && (
        <details open className="d-more">
          <summary>Расшифровка</summary>
          <p className="pre">{item.transcript}</p>
        </details>
      )}
      {item.image_text && (
        <details className="d-more">
          <summary>Текст со скриншота</summary>
          <p className="pre">{item.image_text}</p>
        </details>
      )}

      <div className="d-proc">
        {processing ? (
          <span>
            <span className="dot amber" /> {item.job_status === "pending" ? "В очереди" : "Обрабатывается"} · первый запуск модели занимает до ~15 с
          </span>
        ) : item.job_status === "failed" ? (
          <span className="err">Ошибка: {item.job_error}</span>
        ) : item.model ? (
          <span>
            Обработано: {item.model} · {item.processing_ms != null ? `${(item.processing_ms / 1000).toFixed(1)} с` : ""}
          </span>
        ) : (
          <span />
        )}
        <div className="grow" />
        <button disabled={processing} onClick={() => api.reprocess(item.id)}>
          {item.job_status === "failed" ? "Повторить" : "Переобработать"}
        </button>
      </div>
    </div>
  );
}

function SourceBadge({ source, processing, onReset }: { source: Item["title_source"]; processing: boolean; onReset: () => void }) {
  if (source === "ai")
    return (
      <div className="badge-row">
        <span className="badge ai">AI</span>
        <span className="muted small">Можно исправить, AI правку больше не перезапишет</span>
      </div>
    );
  if (source === "user")
    return (
      <div className="badge-row">
        <span className="badge user">изменено вами</span>
        <button className="link small" onClick={onReset}>Вернуть вариант AI</button>
      </div>
    );
  return (
    <div className="badge-row">
      <span className="badge">{processing ? "ждёт AI" : "без AI"}</span>
    </div>
  );
}

function Original({ item }: { item: Item }) {
  if (item.kind === "screenshot" && item.attachment_path)
    return (
      <figure className="orig">
        <img src={fileUrl(item.attachment_path)} alt="Скриншот" />
      </figure>
    );
  if (item.kind === "audio" && item.attachment_path)
    return (
      <figure className="orig audio">
        <audio controls src={fileUrl(item.attachment_path)} />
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

function SettingsPanel({ status, onClose }: { status: Status; onClose: () => void }) {
  const [idle, setIdle] = useState(status.idle_minutes);
  return (
    <div className="detail-inner">
      <div className="d-actions">
        <h2 className="h2">Настройки</h2>
        <div className="grow" />
        <button onClick={onClose}>Закрыть</button>
      </div>
      <h3 className="h3">Модели</h3>
      <table className="models">
        <thead>
          <tr>
            <th>Процесс</th>
            <th>Модель</th>
            <th>Состояние</th>
            <th>Простой</th>
          </tr>
        </thead>
        <tbody>
          {status.runtimes.map((r) => (
            <tr key={r.name}>
              <td>
                <code>{r.name}</code>
                {!r.binary && <div className="err small">бинарник не найден</div>}
              </td>
              <td>
                {r.model}
                {!r.model_present && <div className="err small">файл модели не найден</div>}
              </td>
              <td>
                <span className={"dot " + (r.state === "running" ? "green" : r.state === "starting" ? "amber" : "gray")} />{" "}
                {r.state === "running" ? `работает · pid ${r.pid ?? "…"}` : r.state === "starting" ? "загружается…" : "выгружена"}
                {r.last_error && <div className="err small">{r.last_error}</div>}
              </td>
              <td>{r.idle_secs != null ? fmtSecs(r.idle_secs) : "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="settings-row">
        <label>
          Выгружать модели после простоя, мин:{" "}
          <input
            type="number"
            min={1}
            max={240}
            value={idle}
            onChange={(e) => setIdle(Number(e.target.value))}
            onBlur={() => api.setIdleMinutes(idle)}
          />
        </label>
        <button onClick={() => api.stopRuntimes()}>Выгрузить сейчас</button>
      </div>
      <div className="settings-row">
        <span>
          Запись экрана:{" "}
          {status.screen_permission ? <b className="ok">разрешена</b> : <b className="err">нет доступа</b>}
        </span>
        {!status.screen_permission && <button onClick={() => api.openPermissionSettings("screen")}>Открыть настройки</button>}
      </div>
      <div className="settings-row">
        <span className="muted small">Данные: {status.data_dir}</span>
        <button onClick={() => api.revealDataDir()}>Показать в Finder</button>
      </div>
      <h3 className="h3">Клавиши</h3>
      <dl className="hotkeys">
        <dt>Ctrl+Option+Space</dt><dd>открыть Stack</dd>
        <dt>Ctrl+Option+T</dt><dd>заметка</dd>
        <dt>Ctrl+Option+S</dt><dd>скриншот</dd>
        <dt>Ctrl+Option+R</dt><dd>запись голоса</dd>
        <dt>↑ ↓ или J K</dt><dd>выбор записи</dd>
        <dt>T</dt><dd>теги</dd>
        <dt>⌘C</dt><dd>копировать как Markdown</dd>
        <dt>⌘⌫</dt><dd>удалить</dd>
        <dt>⌘F</dt><dd>поиск</dd>
        <dt>⌘,</dt><dd>настройки</dd>
      </dl>
    </div>
  );
}

function SearchIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden="true">
      <circle cx="11" cy="11" r="7" />
      <path d="M20 20l-3.5-3.5" />
    </svg>
  );
}

function MicIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
      <rect x="9" y="3" width="6" height="12" rx="3" />
      <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
    </svg>
  );
}

function TrashIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
      <path
        d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5M7 7v4M9 7v4"
        stroke="currentColor"
        strokeWidth="1.3"
        fill="none"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function GearIcon() {
  return (
    <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true">
      <circle cx="8" cy="8" r="2.2" stroke="currentColor" strokeWidth="1.3" fill="none" />
      <path
        d="M8 1.8v1.6M8 12.6v1.6M1.8 8h1.6M12.6 8h1.6M3.6 3.6l1.1 1.1M11.3 11.3l1.1 1.1M3.6 12.4l1.1-1.1M11.3 4.7l1.1-1.1"
        stroke="currentColor"
        strokeWidth="1.3"
        strokeLinecap="round"
      />
    </svg>
  );
}

function TextIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <path d="M3 4h10M3 8h10M3 12h6" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" />
    </svg>
  );
}

function CameraIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <path
        d="M2 5.5A1.5 1.5 0 0 1 3.5 4h1.6l1-1.5h3.8l1 1.5h1.6A1.5 1.5 0 0 1 14 5.5v6A1.5 1.5 0 0 1 12.5 13h-9A1.5 1.5 0 0 1 2 11.5z"
        stroke="currentColor"
        strokeWidth="1.3"
        fill="none"
        strokeLinejoin="round"
      />
      <circle cx="8" cy="8.5" r="2.3" stroke="currentColor" strokeWidth="1.3" fill="none" />
    </svg>
  );
}

function CopyIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <rect x="5.5" y="5.5" width="8" height="8" rx="1.5" stroke="currentColor" strokeWidth="1.3" fill="none" />
      <path d="M10.5 3.5v-.5A1.5 1.5 0 0 0 9 1.5H4A1.5 1.5 0 0 0 2.5 3v5A1.5 1.5 0 0 0 4 9.5h.5" stroke="currentColor" strokeWidth="1.3" fill="none" />
    </svg>
  );
}

function CheckIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <path d="M3 8.5l3.2 3L13 4.5" stroke="currentColor" strokeWidth="1.6" fill="none" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}
