import { invoke, convertFileSrc } from "@tauri-apps/api/core";
import type { Lang } from "./i18n";

/** "original": what the user wrote, if the note's text has become another one. */
export type AttachmentKind = "image" | "audio" | "original";
export type Source = "user" | "ai" | "placeholder";
export type JobStatus = "pending" | "running" | "completed" | "failed" | "cancelled";

export interface Tag {
  id: string;
  name: string;
}

export interface Attachment {
  id: string;
  kind: AttachmentKind;
  path: string | null;
  /** Read in the picture, heard in the recording, or the original text itself. */
  text: string | null;
}

export interface Item {
  id: string;
  created_at: number;
  updated_at: number;
  title: string;
  title_source: Source;
  text: string;
  text_source: Source;
  /** The text for the list, empty if the title says it all. */
  preview: string;
  attachments: Attachment[];
  archived: boolean;
  tags: Tag[];
  suggested_tags: string[];
  job_status: JobStatus | null;
  job_error: string | null;
  reminder: Reminder | null;
}

export type RepeatUnit = "minute" | "hour" | "day" | "week" | "month";
export interface Repeat {
  every: number;
  unit: RepeatUnit;
}
export interface Reminder {
  /** Local time, "2026-12-13T09:00". */
  start: string;
  repeat: Repeat | null;
  /** null: a one-time reminder that has passed. */
  next_at: number | null;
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
  model_present: boolean;
  binary: string | null;
  idle_secs: number | null;
  last_error: string | null;
}

/** A model nobody uses, because its processing is turned off, is neither shown nor asked for. */
export const isUsed = (r: RuntimeStatus, s: Status) => (r.name === "whisper-server" ? s.process_audio : s.process_notes);

/** A note without AI only because there is no model yet; the banner says so once for all. */
export const waitsForModel = (i: Item) => i.job_status === "failed" && !!i.job_error?.startsWith("model file missing");

export interface Status {
  runtimes: RuntimeStatus[];
  pending: number;
  recording_secs: number | null;
  screen_permission: boolean;
  data_dir: string;
  /** The main switch; the two below are also off without it. */
  process_notes: boolean;
  process_screenshots: boolean;
  process_audio: boolean;
}

export interface Profile {
  id: string;
  name: string;
  /** Its items, with the archived ones. */
  count: number;
}

export interface Profiles {
  active: string;
  profiles: Profile[];
}

/** Screenshot waiting for its optional comment. */
export interface CommentTarget {
  id: string;
  path: string;
}

/** llama: cards from text and images; whisper: speech. */
export type ModelKind = "llama" | "whisper";

export type PromptKind = "card" | "reminder";

export interface Prompt {
  kind: PromptKind;
  text: string;
  /** Not the default one. */
  custom: boolean;
}

export interface Models {
  /** `file` of the model in use. */
  active: string;
  installed: { file: string; label: string; size: number }[];
}

export interface RemoteFile {
  path: string;
  size: number;
}

export interface DownloadState {
  kind: ModelKind;
  label: string;
  done: number;
  total: number;
  phase: "downloading" | "verifying" | "failed";
  error: string | null;
}

export interface RecordingState {
  secs: number;
  level: number;
}

export type Theme = "system" | "light" | "dark";

export type HotkeyAction = "stack" | "note" | "screenshot" | "voice";

export interface Hotkey {
  action: HotkeyAction;
  /** "control+alt+KeyT"; null: turned off. */
  keys: string | null;
  default: string;
}

/** MCP server for agents such as Claude Code. */
export interface AgentAccess {
  on: boolean;
  /** The app runs from a path that will change: it has to be in Applications first. */
  misplaced: boolean;
  clients: AgentClient[];
}

export interface AgentClient {
  id: string;
  name: string;
  /** "install": a button; "command": for Terminal; "config": for the `file` of the app. */
  kind: "install" | "command" | "config";
  text: string;
  file: string | null;
}

export interface Language {
  /** "system" or a language code. */
  setting: string;
  resolved: Lang;
  system: Lang;
}

export const api = {
  listItems: (query: string | null, archived: boolean) => invoke<Item[]>("list_items", { query, archived }),
  quickAdd: (text: string) => invoke<string>("quick_add", { text }),
  setField: (id: string, field: "title" | "text", value: string | null) =>
    invoke<void>("set_field", { id, field, value }),
  listProfiles: () => invoke<Profiles>("list_profiles"),
  selectProfile: (id: string) => invoke<void>("select_profile", { id }),
  createProfile: (name: string) => invoke<void>("create_profile", { name }),
  renameProfile: (id: string, name: string) => invoke<void>("rename_profile", { id, name }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  setProcessing: (kind: "image" | "audio", on: boolean) => invoke<void>("set_processing", { kind, on }),
  setAi: (on: boolean) => invoke<void>("set_ai", { on }),
  clearStack: (profile: string) => invoke<number>("clear_stack", { profile }),
  commentTarget: () => invoke<CommentTarget | null>("comment_target"),
  saveComment: (text: string | null) => invoke<void>("save_comment", { text }),
  startDictation: () => invoke<void>("start_dictation"),
  stopDictation: () => invoke<string>("stop_dictation"),
  archiveItem: (id: string, archived: boolean) => invoke<void>("archive_item", { id, archived }),
  deleteItem: (id: string) => invoke<void>("delete_item", { id }),
  attachImage: async (item: string, file: File) =>
    invoke<void>("attach_image", new Uint8Array(await file.arrayBuffer()), {
      headers: { item, extension: file.type.replace(/^image\//, "").replace(/\W.*/, "") },
    }),
  removeAttachment: (id: string, attachment: string) => invoke<void>("remove_attachment", { id, attachment }),
  addTag: (id: string, name: string) => invoke<void>("add_tag", { id, name }),
  removeTag: (id: string, tagId: string) => invoke<void>("remove_tag", { id, tagId }),
  listTags: () => invoke<TagStat[]>("list_tags"),
  captureScreenshot: () => invoke<void>("capture_screenshot"),
  toggleRecording: () => invoke<void>("toggle_recording"),
  saveRecording: () => invoke<void>("save_recording"),
  cancelRecording: () => invoke<void>("cancel_recording"),
  recordingState: () => invoke<RecordingState | null>("recording_state"),
  status: () => invoke<Status>("status"),
  prompts: () => invoke<Prompt[]>("prompts"),
  /** null: back to the default. */
  setPrompt: (kind: PromptKind, text: string | null) => invoke<void>("set_prompt", { kind, text }),
  stopRuntimes: () => invoke<void>("stop_runtimes"),
  listModels: (kind: ModelKind) => invoke<Models>("list_models", { kind }),
  selectModel: (kind: ModelKind, file: string) => invoke<void>("select_model", { kind, file }),
  deleteModel: (kind: ModelKind, file: string) => invoke<void>("delete_model", { kind, file }),
  hfFiles: (kind: ModelKind, repo: string) => invoke<RemoteFile[]>("hf_files", { kind, repo }),
  downloadModel: (kind: ModelKind, repo: string, file: string) => invoke<void>("download_model", { kind, repo, file }),
  setReminder: (id: string, start: string, repeat: Repeat | null) => invoke<void>("set_reminder", { id, start, repeat }),
  removeReminder: (id: string) => invoke<void>("remove_reminder", { id }),
  takeOpenItem: () => invoke<string | null>("take_open_item"),
  downloadDefaultModels: () => invoke<void>("download_default_models"),
  cancelDownload: () => invoke<void>("cancel_download"),
  downloadState: () => invoke<DownloadState | null>("download_state"),
  openPermissionSettings: (pane: string) =>
    invoke<void>("open_permission_settings", { pane }),
  revealDataDir: () => invoke<void>("reveal_data_dir"),
  showQuickAdd: () => invoke<void>("show_quick_add"),
  hideQuickAdd: () => invoke<void>("hide_quick_add"),
  getLanguage: () => invoke<Language>("get_language"),
  setLanguage: (setting: string) => invoke<void>("set_language", { setting }),
  getTheme: () => invoke<Theme>("get_theme"),
  setTheme: (theme: Theme) => invoke<void>("set_theme", { theme }),
  hotkeys: () => invoke<Hotkey[]>("list_hotkeys"),
  setHotkey: (action: HotkeyAction, keys: string | null) => invoke<void>("set_hotkey", { action, keys }),
  resetHotkeys: () => invoke<void>("reset_hotkeys"),
  listenHotkeys: (on: boolean) => invoke<void>("listen_hotkeys", { on }),
  agentAccess: () => invoke<AgentAccess>("agent_access"),
  installInClaudeDesktop: () => invoke<void>("install_in_claude_desktop"),
  setAgentAccess: (on: boolean) => invoke<void>("set_agent_access", { on }),
  restartApp: () => invoke<void>("restart_app"),
};

export function fileUrl(path: string): string {
  return convertFileSrc(path);
}

/** Thumbnail lives next to the image: attachments/images/x.png → attachments/thumbs/x.png */
export function thumbUrl(path: string): string {
  return convertFileSrc(path.replace("/attachments/images/", "/attachments/thumbs/"));
}
