import type { AttachmentKind, Item } from "./api";
import { getLang, LOCALES, t } from "./i18n";

export const has = (it: Item, kind: AttachmentKind) => it.attachments.some((a) => a.kind === kind);

const locale = () => LOCALES[getLang()];

export function timeLabel(ms: number, now: Date = new Date()): string {
  const d = new Date(ms);
  const hm = d.toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return hm;
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return t("yesterday", { time: hm });
  const year = d.getFullYear() === now.getFullYear() ? undefined : "numeric";
  return d.toLocaleDateString(locale(), { year, day: "numeric", month: "short" }) + ` ${hm}`;
}

/** The year is shown only when it is not the current one. */
export function dateTimeLabel(ms: number, now: Date = new Date()): string {
  const d = new Date(ms);
  const year = d.getFullYear() === now.getFullYear() ? undefined : "numeric";
  return d.toLocaleString(locale(), { year, day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
}

/** Title to show: the item's own, or "Picture, 12 Dec 14:05" while it has none. */
export function displayTitle(it: Item): string {
  return it.title || `${t(has(it, "image") ? "image" : has(it, "audio") ? "audio" : "text")}, ${dateTimeLabel(it.created_at)}`;
}

export function toMarkdown(it: Item): string {
  const lines = [`## ${displayTitle(it)}`, ""];
  if (it.preview) lines.push(it.preview, "");
  if (it.tags.length) lines.push(it.tags.map((t) => `#${t.name.replace(/\s+/g, "-")}`).join(" "), "");
  for (const a of it.attachments) {
    if (a.text && a.kind !== "image" && a.text !== it.text) lines.push("> " + a.text.replace(/\n/g, "\n> "), "");
    if (a.path) lines.push(`![](file://${encodeURI(a.path)})`, "");
  }
  return lines.join("\n").trim() + "\n";
}

export function fmtSecs(s: number): string {
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Decimal units, like Finder and Hugging Face. */
export function fmtSize(bytes: number): string {
  return bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;
}
