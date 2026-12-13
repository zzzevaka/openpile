import { useRef, useState } from "react";
import { api, Attachment, fileUrl, Item, TagStat } from "./api";
import { AudioPlayer } from "./AudioPlayer";
import { useDraft } from "./draft";
import { useAutosize } from "./autosize";
import { displayTitle, has } from "./format";
import { t } from "./i18n";
import { CheckIcon, CopyIcon, ImageIcon, TrashIcon } from "./icons";
import { ReminderLine, ReminderMenu } from "./Reminder";

/** The open card: editable title, text and tags, then the attachments. */
export function Detail({
  item,
  allTags,
  onDelete,
  onCopy,
}: {
  item: Item;
  allTags: TagStat[];
  onDelete: () => void;
  onCopy: () => void;
}) {
  const title = useDraft(item.title, (text) => {
    if (text) api.setField(item.id, "title", text);
  });
  const desc = useDraft(item.text, (text) => api.setField(item.id, "text", text));
  const [tagText, setTagText] = useState("");
  const [copied, setCopied] = useState(false);
  const [editReminder, setEditReminder] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const attach = async (files: FileList | null) => {
    for (const file of Array.from(files ?? [])) if (file.type.startsWith("image/")) await api.attachImage(item.id, file);
  };
  const addTag = async (name: string) => {
    if (!name.trim()) return;
    await api.addTag(item.id, name);
    setTagText("");
  };
  const existingNames = new Set(allTags.map((tag) => tag.name.toLowerCase()));
  const processing = item.job_status === "pending" || item.job_status === "running";
  const noSpeech = has(item, "audio") && !has(item, "image") && item.job_status === "completed" && !item.text;

  return (
    <div
      className="detail-inner"
      onPaste={(e) => {
        // Text with a picture of it, as from a spreadsheet, is pasted as text.
        if (!e.clipboardData.files.length || e.clipboardData.getData("text/plain")) return;
        e.preventDefault();
        attach(e.clipboardData.files);
      }}
    >
      <div className="d-fields">
        <div className="d-head">
          <textarea
            ref={useAutosize(title.value)}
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
          <ReminderMenu item={item} open={editReminder} onToggle={setEditReminder} />
          <button className="icon-btn" onClick={() => picker.current?.click()} title={t("addPictures")} aria-label={t("addPictures")}>
            <ImageIcon />
          </button>
          <input
            ref={picker}
            type="file"
            accept="image/*"
            multiple
            hidden
            onChange={async (e) => {
              const input = e.target;
              await attach(input.files);
              input.value = ""; // the same picture may be chosen again
            }}
          />
          <button
            className={"icon-btn" + (copied ? " done" : "")}
            onClick={() => {
              onCopy();
              setCopied(true);
              setTimeout(() => setCopied(false), 1200);
            }}
            title={copied ? t("copied") : t("copyMd")}
            aria-label={t("copyMd")}
          >
            {copied ? <CheckIcon /> : <CopyIcon />}
          </button>
          <button className="icon-btn danger-icon" onClick={onDelete} title={t("delete")} aria-label={t("delete")}>
            <TrashIcon />
          </button>
        </div>
        {item.reminder && <ReminderLine reminder={item.reminder} onClick={() => setEditReminder(true)} />}
        {item.title_source === "user" && (
          <button className="link small" onClick={() => api.setField(item.id, "title", null)}>
            {t("resetAi")}
          </button>
        )}
        <textarea
          ref={useAutosize(desc.value)}
          className="d-desc"
          rows={3}
          {...desc}
          placeholder={processing ? t("descWaiting") : noSpeech ? t("noSpeech") : t("text")}
          aria-label={t("itemText")}
        />
        {item.text_source === "user" && (
          <button className="link" onClick={() => api.setField(item.id, "text", null)}>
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

      {item.attachments.map((a) => (
        <AttachmentView key={a.id} attachment={a} item={item} />
      ))}
    </div>
  );
}

const WORDS = { image: "imageText", audio: "transcript", original: "originalText" } as const;

/** A picture, a recording or the original text. */
function AttachmentView({ attachment: a, item }: { attachment: Attachment; item: Item }) {
  const label = t(a.kind === "image" ? "removePicture" : "removeRecording");
  return (
    <div className="attachment">
      {a.path && (
        <figure className={"orig" + (a.kind === "audio" ? " audio" : "")}>
          {a.kind === "audio" ? <AudioPlayer src={fileUrl(a.path)} /> : <img src={fileUrl(a.path)} alt={t("image")} />}
          <button className="icon-btn danger-icon" onClick={() => api.removeAttachment(item.id, a.id)} title={label} aria-label={label}>
            <TrashIcon />
          </button>
        </figure>
      )}
      {a.text && a.text !== item.text && (
        <details className="d-more">
          <summary>{t(WORDS[a.kind])}</summary>
          <p className="pre">{a.text}</p>
        </details>
      )}
    </div>
  );
}
