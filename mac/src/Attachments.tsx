import { useEffect, useState } from "react";
import { api, Attachment, fileUrl, Item } from "./api";
import { AudioPlayer } from "./AudioPlayer";
import { useT } from "./i18n";
import { ChevronIcon, CloseIcon, TextIcon, TrashIcon } from "./icons";

/** As in a messenger: pictures as an album, recordings as voice messages, the original text as a quote. */
export function Attachments({ item }: { item: Item }) {
  const t = useT();
  const [open, setOpen] = useState<string | null>(null);
  const pictures = item.attachments.filter((a) => a.kind === "image" && a.path);
  return (
    <>
      {pictures.length > 0 && (
        <div className={"album" + (pictures.length === 1 ? " single" : "")}>
          {rows(pictures).map((row) => (
            <div key={row[0].id} className={`album-row of-${row.length}`}>
              {row.map((p) => (
                <button key={p.id} className="album-cell" onClick={() => setOpen(p.id)} aria-label={t("openPicture")}>
                  <img src={fileUrl(p.path!)} alt={t("image")} />
                </button>
              ))}
            </div>
          ))}
        </div>
      )}
      {item.attachments.map((a) =>
        a.kind === "audio" && a.path ? (
          <Voice key={a.id} item={item} recording={a} />
        ) : a.kind === "original" ? (
          <blockquote key={a.id} className="quote">
            <div className="quote-label">{t("originalText")}</div>
            <p className="pre">{a.text}</p>
          </blockquote>
        ) : null,
      )}
      {open && <Lightbox item={item} pictures={pictures} shown={open} onShow={setOpen} />}
    </>
  );
}

/** 2: [2], 3: [1, 2], 4: [2, 2], 5: [2, 3], 6: [3, 3], 7: [2, 2, 3] … */
export function rows<T>(all: T[]): T[][] {
  const n = all.length;
  const sizes = n === 3 ? [1, 2] : n === 1 ? [1] : n % 3 === 1 ? [2, 2] : n % 3 === 2 ? [2] : [];
  const out: T[][] = [];
  for (let at = 0; at < n; ) {
    const size = sizes.shift() ?? 3;
    out.push(all.slice(at, at + size));
    at += size;
  }
  return out;
}

function Voice({ item, recording }: { item: Item; recording: Attachment }) {
  const t = useT();
  const [reading, setReading] = useState(false);
  // Not repeated if it is all that the note says.
  const words = recording.text !== item.text ? recording.text : null;
  return (
    <div className="voice">
      <div className="voice-line">
        <AudioPlayer src={fileUrl(recording.path!)} />
        {words && (
          <button className="icon-btn" onClick={() => setReading(!reading)} aria-expanded={reading} title={t("transcript")} aria-label={t("transcript")}>
            <TextIcon />
          </button>
        )}
        <button
          className="icon-btn danger-icon on-hover"
          onClick={() => api.removeAttachment(item.id, recording.id)}
          title={t("removeRecording")}
          aria-label={t("removeRecording")}
        >
          <TrashIcon />
        </button>
      </div>
      {reading && words && <p className="pre">{words}</p>}
    </div>
  );
}

/** A picture over the whole window: arrows to the others, Esc or a click beside it closes. */
function Lightbox({
  item,
  pictures,
  shown,
  onShow,
}: {
  item: Item;
  pictures: Attachment[];
  shown: string;
  onShow: (id: string | null) => void;
}) {
  const t = useT();
  const [reading, setReading] = useState(false);
  const i = pictures.findIndex((p) => p.id === shown);
  const picture = pictures[i];
  const go = (to: number) => pictures[to] && onShow(pictures[to].id);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onShow(null);
      else if (e.key === "ArrowLeft") go(i - 1);
      else if (e.key === "ArrowRight") go(i + 1);
      else return;
      // Before the window's own Esc.
      e.preventDefault();
      e.stopImmediatePropagation();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });
  // Gone meanwhile, as by an agent or a second window.
  useEffect(() => {
    if (!picture) onShow(null);
  }, [picture]);
  if (!picture) return null;

  const remove = () => {
    onShow((pictures[i + 1] ?? pictures[i - 1])?.id ?? null);
    api.removeAttachment(item.id, picture.id);
  };
  return (
    <div className="lightbox" role="dialog" aria-modal="true" aria-label={t("image")} onClick={() => onShow(null)}>
      <div className="lightbox-bar" onClick={(e) => e.stopPropagation()}>
        <button className="icon-btn" onClick={() => onShow(null)} title={t("close")} aria-label={t("close")}>
          <CloseIcon />
        </button>
        <span className="grow lightbox-count">{pictures.length > 1 && `${i + 1} / ${pictures.length}`}</span>
        {picture.text && (
          <button className="icon-btn" onClick={() => setReading(!reading)} aria-expanded={reading} title={t("imageText")} aria-label={t("imageText")}>
            <TextIcon />
          </button>
        )}
        <button className="icon-btn" onClick={remove} title={t("removePicture")} aria-label={t("removePicture")}>
          <TrashIcon />
        </button>
      </div>
      <img src={fileUrl(picture.path!)} alt={t("image")} onClick={(e) => e.stopPropagation()} />
      {i > 0 && (
        <button className="lightbox-go left" onClick={(e) => (e.stopPropagation(), go(i - 1))} aria-label={t("previous")}>
          <ChevronIcon />
        </button>
      )}
      {i < pictures.length - 1 && (
        <button className="lightbox-go right" onClick={(e) => (e.stopPropagation(), go(i + 1))} aria-label={t("next")}>
          <ChevronIcon />
        </button>
      )}
      {reading && picture.text && (
        <p className="pre lightbox-text" onClick={(e) => e.stopPropagation()}>
          {picture.text}
        </p>
      )}
    </div>
  );
}
