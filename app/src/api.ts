import { invoke, convertFileSrc } from "@tauri-apps/api/core";

export type Kind = "text" | "screenshot" | "audio";
export type Source = "user" | "ai" | "placeholder";
export type JobStatus = "pending" | "running" | "completed" | "failed" | "cancelled";

export interface Tag {
  id: string;
  name: string;
}

export interface Item {
  id: string;
  kind: Kind;
  created_at: number;
  updated_at: number;
  archived: boolean;
  title: string;
  title_source: Source;
  description: string;
  description_source: Source;
  content_text: string | null;
  attachment_path: string | null;
  transcript: string | null;
  image_text: string | null;
  tags: Tag[];
  suggested_tags: string[];
  job_status: JobStatus | null;
  job_error: string | null;
  model: string | null;
  processing_ms: number | null;
}

export interface TagStat {
  id: string;
  name: string;
  count: number;
}

export interface RuntimeStatus {
  name: string;
  model: string;
  state: "stopped" | "starting" | "running";
  pid: number | null;
  port: number | null;
  model_present: boolean;
  binary: string | null;
  idle_secs: number | null;
  last_error: string | null;
}

export interface Status {
  runtimes: RuntimeStatus[];
  pending: number;
  recording_secs: number | null;
  screen_permission: boolean;
  idle_minutes: number;
  data_dir: string;
}

export interface ListQuery {
  archived: boolean;
  query?: string;
  tag_id?: string;
}

export const api = {
  listItems: (query: ListQuery) => invoke<Item[]>("list_items", { query }),
  quickAdd: (text: string, tags: string[]) => invoke<string>("quick_add", { text, tags }),
  setField: (id: string, field: "title" | "description", value: string | null) =>
    invoke<void>("set_field", { id, field, value }),
  setArchived: (id: string, archived: boolean) => invoke<void>("set_archived", { id, archived }),
  deleteItem: (id: string) => invoke<void>("delete_item", { id }),
  addTag: (id: string, name: string) => invoke<void>("add_tag", { id, name }),
  removeTag: (id: string, tagId: string) => invoke<void>("remove_tag", { id, tagId }),
  listTags: () => invoke<TagStat[]>("list_tags"),
  reprocess: (id: string) => invoke<void>("reprocess", { id }),
  captureScreenshot: () => invoke<void>("capture_screenshot"),
  toggleRecording: () => invoke<void>("toggle_recording"),
  status: () => invoke<Status>("status"),
  setIdleMinutes: (minutes: number) => invoke<void>("set_idle_minutes", { minutes }),
  stopRuntimes: () => invoke<void>("stop_runtimes"),
  openPermissionSettings: (pane: "screen" | "microphone") =>
    invoke<void>("open_permission_settings", { pane }),
  revealDataDir: () => invoke<void>("reveal_data_dir"),
  hideQuickAdd: () => invoke<void>("hide_quick_add"),
  restartApp: () => invoke<void>("restart_app"),
};

export function fileUrl(path: string): string {
  return convertFileSrc(path);
}

/** Thumbnail lives next to the image: attachments/images/x.png → attachments/thumbs/x.png */
export function thumbUrl(path: string): string {
  return convertFileSrc(path.replace("/attachments/images/", "/attachments/thumbs/"));
}

const KIND_LABEL: Record<Kind, string> = { text: "Текст", screenshot: "Скриншот", audio: "Аудио" };
export const kindLabel = (k: Kind) => KIND_LABEL[k];

export function timeLabel(ms: number): string {
  const d = new Date(ms);
  const now = new Date();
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
