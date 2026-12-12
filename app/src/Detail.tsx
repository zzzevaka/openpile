import { useState } from "react";
import { api, fileUrl, Item, TagStat } from "./api";
import { AudioPlayer } from "./AudioPlayer";
import { useDraft } from "./draft";
import { displayTitle } from "./format";
import { t } from "./i18n";
import { BellIcon, CheckIcon, CopyIcon, TrashIcon } from "./icons";
import { ReminderEditor, ReminderLine } from "./Reminder";

/** The open card: editable title, description and tags, then the original. */
export function Detail({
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
  const title = useDraft(item.title, (text) => {
    if (text) api.setField(item.id, "title", text);
  });
  const desc = useDraft(item.description, (text) => api.setField(item.id, "description", text));
  const [tagText, setTagText] = useState("");
  const [copied, setCopied] = useState(false);
  const [editReminder, setEditReminder] = useState(false);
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
            {...title}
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
          {...desc}
          placeholder={processing ? t("descWaiting") : noSpeech ? t("noSpeech") : t("description")}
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
            maxLength={40}
            onChange={(e) => setTagText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault();
                addTag(tagText);
              } else if (e.key === "Backspace" && !e.repeat && !tagText && item.tags.length) {
                // Not on repeat: holding the key to erase the text must not go on to the tags.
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
