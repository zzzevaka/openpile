import type { Item, Kind } from "./api";

const KIND_LABEL: Record<Kind, string> = { text: "Текст", screenshot: "Скриншот", audio: "Аудио" };
export const kindLabel = (k: Kind) => KIND_LABEL[k];

export function timeLabel(ms: number, now: Date = new Date()): string {
  const d = new Date(ms);
  const hm = d.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return hm;
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return `вчера ${hm}`;
  return d.toLocaleDateString("ru-RU", { day: "numeric", month: "short" }) + ` ${hm}`;
}

export function toMarkdown(it: Item): string {
  const lines = [`## ${it.title}`, ""];
  if (it.description) lines.push(it.description, "");
  if (it.tags.length) lines.push(it.tags.map((t) => `#${t.name.replace(/\s+/g, "-")}`).join(" "), "");
  if (it.content_text) lines.push(it.content_text, "");
  if (it.transcript) lines.push("> " + it.transcript.replace(/\n/g, "\n> "), "");
  if (it.attachment_path) lines.push(`![](file://${encodeURI(it.attachment_path)})`, "");
  return lines.join("\n").trim() + "\n";
}

export function fmtSecs(s: number): string {
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Russian plural: 1 запись, 2 записи, 5 записей. */
export function plural(n: number, one: string, few: string, many: string): string {
  const m10 = n % 10;
  const m100 = n % 100;
  if (m10 === 1 && m100 !== 11) return one;
  if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return few;
  return many;
}
