import { fileUrl, Item, thumbUrl, waitsForModel } from "./api";
import { displayTitle, has, timeLabel } from "./format";
import { errorText, t } from "./i18n";
import { ArchiveIcon, BellIcon, MicIcon, TrashIcon, UnarchiveIcon } from "./icons";
import { reminderLabel } from "./Reminder";

/** One item in the list. */
export function Row({
  item,
  active,
  onClick,
  onArchive,
  onDelete,
}: {
  item: Item;
  active: boolean;
  onClick: () => void;
  onArchive: () => void;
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
            {item.job_status === "pending" ? t("queued") : item.attachments.some((a) => a.kind === "audio" && a.text === null) ? t("transcribing") : t("processing")}
          </div>
        ) : item.job_status === "failed" && !waitsForModel(item) ? (
          <div className="row-status failed">{t("failed", { error: errorText(item.job_error) })}</div>
        ) : (
          item.preview && <div className="row-desc">{item.preview}</div>
        )}
        <div className="row-meta">
          {item.tags.map((tag) => (
            <span key={tag.id} className="chip">{tag.name}</span>
          ))}
          <span>{timeLabel(item.created_at)}</span>
          {item.reminder?.next_at && !item.archived && (
            <span className="row-reminder">
              <BellIcon size={11} /> {reminderLabel(item.reminder)}
            </span>
          )}
        </div>
      </div>
      <button
        className="row-del archive"
        title={t(item.archived ? "unarchiveItem" : "archiveItem")}
        aria-label={t(item.archived ? "unarchiveItem" : "archiveItem")}
        onClick={(e) => {
          e.stopPropagation();
          onArchive();
        }}
      >
        {item.archived ? <UnarchiveIcon /> : <ArchiveIcon />}
      </button>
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
  const path = item.attachments.find((a) => a.kind === "image" && a.path)?.path;
  if (path) {
    return <img className="thumb" src={thumbUrl(path)} alt="" onError={(e) => ((e.target as HTMLImageElement).src = fileUrl(path))} />;
  }
  return <div className="thumb icon" aria-hidden="true">{has(item, "audio") ? <MicIcon /> : "Aa"}</div>;
}
