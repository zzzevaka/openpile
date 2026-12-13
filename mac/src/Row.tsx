import { fileUrl, Item, thumbUrl, waitsForModel } from "./api";
import { displayTitle, kindLabel, timeLabel } from "./format";
import { errorText, t } from "./i18n";
import { BellIcon, MicIcon, TrashIcon } from "./icons";
import { reminderLabel } from "./Reminder";

/** One item in the list. */
export function Row({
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
        ) : item.job_status === "failed" && !waitsForModel(item) ? (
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
