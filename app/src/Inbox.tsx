import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, fileUrl, Item, Kind, Status, TagStat, thumbUrl } from "./api";
import { fmtSecs, kindLabel, plural, timeLabel, toMarkdown } from "./format";

type StatusFilter = "queue" | "failed" | null;

export function Inbox() {
  const [archived, setArchived] = useState(false);
  const [query, setQuery] = useState("");
  const [tagId, setTagId] = useState<string | null>(null);
  const [kind, setKind] = useState<Kind | null>(null);
  const [statusFilter, setStatusFilter] = useState<StatusFilter>(null);
  const [items, setItems] = useState<Item[]>([]);
  const [tags, setTags] = useState<TagStat[]>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [status, setStatus] = useState<Status | null>(null);
  const [permission, setPermission] = useState<string | null>(null);
  const [showModels, setShowModels] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  const tagInputRef = useRef<HTMLInputElement>(null);

  // Responses can arrive out of order (typing in search): only the latest request wins.
  const loadSeq = useRef(0);
  const load = useCallback(async () => {
    const seq = ++loadSeq.current;
    try {
      const [list, tagList] = await Promise.all([
        api.listItems({ archived, query: query || undefined, tag_id: tagId ?? undefined }),
        api.listTags(),
      ]);
      if (seq !== loadSeq.current) return;
      setItems(list);
      setTags(tagList);
    } catch (e) {
      console.error("load failed", e);
    }
  }, [archived, query, tagId]);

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
    ];
    const t = setInterval(loadStatus, showModels ? 1500 : 5000);
    return () => {
      clearInterval(t);
      subs.forEach((p) => p.then((f) => f()));
    };
  }, [load, loadStatus, showModels]);

  const visible = useMemo(
    () =>
      items.filter(
        (i) =>
          (!kind || i.kind === kind) &&
          (statusFilter !== "queue" || i.job_status === "pending" || i.job_status === "running") &&
          (statusFilter !== "failed" || i.job_status === "failed"),
      ),
    [items, kind, statusFilter],
  );

  const selected = visible.find((i) => i.id === selectedId) ?? visible[0] ?? null;
  const queued = items.filter((i) => i.job_status === "pending" || i.job_status === "running").length;
  const failed = items.filter((i) => i.job_status === "failed").length;

  const move = (delta: number) => {
    if (!visible.length) return;
    const idx = selected ? visible.findIndex((i) => i.id === selected.id) : -1;
    const next = visible[Math.max(0, Math.min(visible.length - 1, idx + delta))];
    setSelectedId(next.id);
    document.getElementById(`row-${next.id}`)?.scrollIntoView({ block: "nearest" });
  };

  const selectAfterRemoval = () => {
    if (!selected) return;
    const idx = visible.findIndex((i) => i.id === selected.id);
    const next = visible[idx + 1] ?? visible[idx - 1];
    setSelectedId(next?.id ?? null);
  };

  const archive = async () => {
    if (!selected) return;
    selectAfterRemoval();
    await api.setArchived(selected.id, !selected.archived);
  };

  const remove = async () => {
    if (!selected) return;
    selectAfterRemoval();
    await api.deleteItem(selected.id);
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
      if (e.metaKey && e.code === "KeyF") {
        e.preventDefault();
        searchRef.current?.focus();
        return;
      }
      if (typing) {
        if (e.key === "Escape") target.blur();
        return;
      }
      if (e.key === "ArrowDown" || e.code === "KeyJ") {
        e.preventDefault();
        move(1);
      } else if (e.key === "ArrowUp" || e.code === "KeyK") {
        e.preventDefault();
        move(-1);
      } else if (e.code === "KeyE" && !e.metaKey) {
        archive();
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

  const nav = (fn: () => void) => () => {
    fn();
    setSelectedId(null);
  };

  return (
    <div className="app">
      <header className="top">
        <h1>{archived ? "Архив" : "Inbox"}</h1>
        <span className="muted">
          {visible.length} {plural(visible.length, "запись", "записи", "записей")}
          {queued > 0 && ` · ${queued} в обработке`}
        </span>
        <div className="grow" />
        <div className="capture-buttons">
          <button onClick={() => api.captureScreenshot()} title="Ctrl+Option+S">Скриншот</button>
          <button
            className={status?.recording_secs != null ? "rec" : ""}
            onClick={() => api.toggleRecording()}
            title="Ctrl+Option+R"
          >
            {status?.recording_secs != null ? `● Стоп ${fmtSecs(status.recording_secs)}` : "Запись"}
          </button>
        </div>
        <label className="search">
          <SearchIcon />
          <input
            ref={searchRef}
            type="search"
            placeholder="Поиск по записям, тексту и расшифровкам"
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
        <nav className="side" aria-label="Фильтры">
          <SideLink active={!archived && !tagId && !kind && !statusFilter} onClick={nav(() => { setArchived(false); setTagId(null); setKind(null); setStatusFilter(null); })}>
            <span>Inbox</span>
          </SideLink>
          <SideLink active={archived && !tagId && !kind && !statusFilter} onClick={nav(() => { setArchived(true); setTagId(null); setKind(null); setStatusFilter(null); })}>
            <span>Архив</span>
          </SideLink>

          <div className="side-h">Тип</div>
          {(["text", "screenshot", "audio"] as Kind[]).map((k) => (
            <SideLink key={k} active={kind === k} onClick={nav(() => setKind(kind === k ? null : k))}>
              <span>{k === "text" ? "Текст" : k === "screenshot" ? "Скриншоты" : "Аудио"}</span>
            </SideLink>
          ))}

          <div className="side-h">Обработка</div>
          <SideLink active={statusFilter === "queue"} onClick={nav(() => setStatusFilter(statusFilter === "queue" ? null : "queue"))}>
            <span>В очереди</span>
            <span className="muted">{queued || ""}</span>
          </SideLink>
          <SideLink active={statusFilter === "failed"} onClick={nav(() => setStatusFilter(statusFilter === "failed" ? null : "failed"))}>
            <span>С ошибкой</span>
            <span className="err-count">{failed || ""}</span>
          </SideLink>

          <div className="side-h">Теги</div>
          {tags.filter((t) => t.count > 0).map((t) => (
            <SideLink key={t.id} active={tagId === t.id} onClick={nav(() => setTagId(tagId === t.id ? null : t.id))}>
              <span className="ellipsis"># {t.name}</span>
              <span className="muted">{t.count}</span>
            </SideLink>
          ))}

          <div className="grow" />
          <button className="models-toggle" onClick={() => setShowModels(!showModels)}>
            <RuntimeDots status={status} /> Модели
          </button>
        </nav>

        <div className="list" role="listbox" aria-label="Записи">
          {visible.length === 0 && (
            <div className="empty">
              {query ? "Ничего не найдено" : archived ? "Архив пуст" : "Пусто. Ctrl+Option+T — заметка, Ctrl+Option+S — скриншот, Ctrl+Option+R — голос."}
            </div>
          )}
          {visible.map((it) => (
            <Row key={it.id} item={it} active={selected?.id === it.id} onClick={() => setSelectedId(it.id)} />
          ))}
        </div>

        <section className="detail" aria-label="Карточка записи">
          {showModels && status ? (
            <ModelsPanel status={status} onClose={() => setShowModels(false)} />
          ) : selected ? (
            <Detail
              key={selected.id}
              item={selected}
              allTags={tags}
              tagInputRef={tagInputRef}
              onArchive={archive}
              onDelete={remove}
              onCopy={copyMd}
            />
          ) : (
            <div className="empty">Выберите запись</div>
          )}
        </section>
      </div>

      <footer className="keys">
        <span>↑ ↓ выбор</span>
        <span>E архив</span>
        <span>T теги</span>
        <span>⌘C Markdown</span>
        <span>⌘⌫ удалить</span>
        <span>⌘F поиск</span>
      </footer>
    </div>
  );
}

function SideLink({ active, onClick, children }: { active: boolean; onClick: () => void; children: React.ReactNode }) {
  return (
    <button className={"side-link" + (active ? " active" : "")} onClick={onClick}>
      {children}
    </button>
  );
}

function Row({ item, active, onClick }: { item: Item; active: boolean; onClick: () => void }) {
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
  onArchive,
  onDelete,
  onCopy,
}: {
  item: Item;
  allTags: TagStat[];
  tagInputRef: React.RefObject<HTMLInputElement | null>;
  onArchive: () => void;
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
        <button onClick={onArchive}>
          {item.archived ? "В Inbox" : "В архив"} <span className="muted">E</span>
        </button>
        <button
          onClick={() => {
            onCopy();
            setCopied(true);
            setTimeout(() => setCopied(false), 1200);
          }}
        >
          {copied ? "Скопировано" : "Копировать как Markdown"}
        </button>
        <button className="danger" onClick={onDelete} title="⌘⌫">Удалить</button>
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

function ModelsPanel({ status, onClose }: { status: Status; onClose: () => void }) {
  const [idle, setIdle] = useState(status.idle_minutes);
  return (
    <div className="detail-inner">
      <div className="d-actions">
        <h2 className="h2">Модели</h2>
        <div className="grow" />
        <button onClick={onClose}>Закрыть</button>
      </div>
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
      <p className="muted small">
        Хоткеи: Ctrl+Option+Space — Inbox, Ctrl+Option+T — заметка, Ctrl+Option+S — скриншот, Ctrl+Option+R — запись голоса.
      </p>
    </div>
  );
}

function RuntimeDots({ status }: { status: Status | null }) {
  if (!status) return null;
  return (
    <span className="rt-dots">
      {status.runtimes.map((r) => (
        <span
          key={r.name}
          title={`${r.name}: ${r.state}`}
          className={"dot " + (r.state === "running" ? "green" : r.state === "starting" ? "amber" : "gray")}
        />
      ))}
    </span>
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
