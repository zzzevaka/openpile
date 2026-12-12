// UI strings in English, Russian and Spanish. The language comes from the backend
// (setting, or the macOS system language); every window re-renders on "language-changed".
import { useEffect, useReducer } from "react";

export type Lang = "en" | "ru" | "es";
export const LANGS: Lang[] = ["en", "ru", "es"];
/** Each language's name in itself, for the picker. */
export const LANG_NAMES: Record<Lang, string> = { en: "English", ru: "Русский", es: "Español" };
export const LOCALES: Record<Lang, string> = { en: "en-US", ru: "ru-RU", es: "es-ES" };

const en = {
  text: "Text",
  screenshot: "Screenshot",
  audio: "Audio",
  textHint: "Text · Ctrl+Option+T",
  screenshotHint: "Screenshot · Ctrl+Option+S",
  recordHint: "Record voice · Ctrl+Option+R",
  stopHint: "Stop recording · Ctrl+Option+R",
  record: "Record",
  search: "Search",
  permScreen:
    "No screen recording access: screenshots contain only the wallpaper. Turn on Put On Stack in System Settings → Privacy & Security → Screen & System Audio Recording, then restart the app.",
  permNoInput: "No microphone found: connect an input device or choose one in System Settings → Sound → Input.",
  permMic: "No microphone access. Turn on Put On Stack in System Settings → Privacy & Security → Microphone.",
  openSettings: "Open Settings",
  restart: "Restart",
  close: "Close",
  items: "Items",
  nothingFound: "Nothing found",
  emptyStack: "Empty. Ctrl+Option+T: note, Ctrl+Option+S: screenshot, Ctrl+Option+R: voice.",
  card: "Item",
  selectItem: "Select an item",
  queued: "Queued…",
  transcribing: "Transcribing…",
  processing: "Processing…",
  failed: "Processing failed: {error}",
  errTimeout: "the model did not answer in {secs} s",
  delete: "Delete",
  deleteItem: "Delete item",
  deleteHint: "Delete · ⌘⌫",
  edited: "edited {time}",
  copied: "Copied",
  copyMd: "Copy as Markdown",
  copyMdHint: "Copy as Markdown · ⌘C",
  title: "Title",
  descWaiting: "AI is writing a description…",
  description: "Description",
  noSpeech: "Silence: no speech recognized",
  resetDesc: "Restore AI description",
  tags: "Tags",
  removeTag: "Remove tag {name}",
  addTag: "+ tag (T)",
  suggested: "Suggested by AI:",
  newTag: " (new)",
  transcript: "Transcript",
  screenText: "Text from the screenshot",
  aiEditable: "You can edit it; AI will not overwrite your change",
  editedByYou: "edited by you",
  resetAi: "Restore AI version",
  waitingAi: "waiting for AI",
  noAi: "no AI",
  settings: "Settings",
  language: "Language",
  systemLang: "System ({name})",
  models: "Models",
  process: "Process",
  model: "Model",
  state: "State",
  idle: "Idle",
  noBinary: "binary not found",
  noModelFile: "model file not found",
  running: "running · pid {pid}",
  loading: "loading…",
  unloaded: "unloaded",
  idleUnload: "Unload models after idle, min:",
  unloadNow: "Unload now",
  screenRec: "Screen recording:",
  allowed: "allowed",
  denied: "no access",
  data: "Data: {dir}",
  showInFinder: "Show in Finder",
  keys: "Keys",
  kOpen: "open Stack",
  kNote: "note",
  kShot: "screenshot",
  kVoice: "voice recording",
  kSelect: "select item",
  kSelectKeys: "↑ ↓ or J K",
  kTags: "tags",
  kCopy: "copy as Markdown",
  kDelete: "delete",
  kSearch: "search",
  kSettings: "settings",
  yesterday: "yesterday {time}",
  voiceRecording: "Voice recording",
  level: "Sound level",
  cancel: "Cancel",
  cancelHint: "Cancel (esc)",
  save: "Save",
  saveHint: "Save (↵)",
  qaPlaceholder: "What to remember?",
  qaHint: "↵ save · ⇧↵ new line · esc",
  empty_note: "The note is empty",
};

export type Key = keyof typeof en;

const ru: Record<Key, string> = {
  text: "Текст",
  screenshot: "Скриншот",
  audio: "Аудио",
  textHint: "Текст · Ctrl+Option+T",
  screenshotHint: "Скриншот · Ctrl+Option+S",
  recordHint: "Запись голоса · Ctrl+Option+R",
  stopHint: "Остановить запись · Ctrl+Option+R",
  record: "Запись",
  search: "Поиск",
  permScreen:
    "Нет доступа к записи экрана: без него снимок содержит только обои. Включите Put On Stack в System Settings → Privacy & Security → Screen & System Audio Recording, затем перезапустите приложение.",
  permNoInput: "Не найден микрофон: подключите устройство ввода или выберите его в System Settings → Sound → Input.",
  permMic: "Нет доступа к микрофону. Включите Put On Stack в System Settings → Privacy & Security → Microphone.",
  openSettings: "Открыть настройки",
  restart: "Перезапустить",
  close: "Закрыть",
  items: "Записи",
  nothingFound: "Ничего не найдено",
  emptyStack: "Пусто. Ctrl+Option+T — заметка, Ctrl+Option+S — скриншот, Ctrl+Option+R — голос.",
  card: "Карточка записи",
  selectItem: "Выберите запись",
  queued: "В очереди…",
  transcribing: "Расшифровка…",
  processing: "Обработка…",
  failed: "Не удалось обработать: {error}",
  errTimeout: "модель не ответила за {secs} с",
  delete: "Удалить",
  deleteItem: "Удалить запись",
  deleteHint: "Удалить · ⌘⌫",
  edited: "изменено {time}",
  copied: "Скопировано",
  copyMd: "Копировать как Markdown",
  copyMdHint: "Копировать как Markdown · ⌘C",
  title: "Заголовок",
  descWaiting: "AI готовит описание…",
  description: "Описание",
  noSpeech: "Тишина: речь не распознана",
  resetDesc: "Вернуть описание AI",
  tags: "Теги",
  removeTag: "Снять тег {name}",
  addTag: "+ тег (T)",
  suggested: "Предложено AI:",
  newTag: " (новый)",
  transcript: "Расшифровка",
  screenText: "Текст со скриншота",
  aiEditable: "Можно исправить, AI правку больше не перезапишет",
  editedByYou: "изменено вами",
  resetAi: "Вернуть вариант AI",
  waitingAi: "ждёт AI",
  noAi: "без AI",
  settings: "Настройки",
  language: "Язык",
  systemLang: "Системный ({name})",
  models: "Модели",
  process: "Процесс",
  model: "Модель",
  state: "Состояние",
  idle: "Простой",
  noBinary: "бинарник не найден",
  noModelFile: "файл модели не найден",
  running: "работает · pid {pid}",
  loading: "загружается…",
  unloaded: "выгружена",
  idleUnload: "Выгружать модели после простоя, мин:",
  unloadNow: "Выгрузить сейчас",
  screenRec: "Запись экрана:",
  allowed: "разрешена",
  denied: "нет доступа",
  data: "Данные: {dir}",
  showInFinder: "Показать в Finder",
  keys: "Клавиши",
  kOpen: "открыть Stack",
  kNote: "заметка",
  kShot: "скриншот",
  kVoice: "запись голоса",
  kSelect: "выбор записи",
  kSelectKeys: "↑ ↓ или J K",
  kTags: "теги",
  kCopy: "копировать как Markdown",
  kDelete: "удалить",
  kSearch: "поиск",
  kSettings: "настройки",
  yesterday: "вчера {time}",
  voiceRecording: "Запись голоса",
  level: "Уровень звука",
  cancel: "Отменить",
  cancelHint: "Отменить (esc)",
  save: "Сохранить",
  saveHint: "Сохранить (↵)",
  qaPlaceholder: "Что запомнить?",
  qaHint: "↵ сохранить · ⇧↵ строка · esc",
  empty_note: "Пустая заметка",
};

const es: Record<Key, string> = {
  text: "Texto",
  screenshot: "Captura",
  audio: "Audio",
  textHint: "Texto · Ctrl+Option+T",
  screenshotHint: "Captura de pantalla · Ctrl+Option+S",
  recordHint: "Grabar voz · Ctrl+Option+R",
  stopHint: "Detener grabación · Ctrl+Option+R",
  record: "Grabar",
  search: "Buscar",
  permScreen:
    "Sin acceso a la grabación de pantalla: las capturas solo muestran el fondo. Activa Put On Stack en Ajustes del Sistema → Privacidad y seguridad → Grabación de pantalla y audio del sistema y reinicia la app.",
  permNoInput: "No se encontró micrófono: conecta un dispositivo de entrada o elígelo en Ajustes del Sistema → Sonido → Entrada.",
  permMic: "Sin acceso al micrófono. Activa Put On Stack en Ajustes del Sistema → Privacidad y seguridad → Micrófono.",
  openSettings: "Abrir Ajustes",
  restart: "Reiniciar",
  close: "Cerrar",
  items: "Notas",
  nothingFound: "No se encontró nada",
  emptyStack: "Vacío. Ctrl+Option+T: nota, Ctrl+Option+S: captura, Ctrl+Option+R: voz.",
  card: "Nota",
  selectItem: "Selecciona una nota",
  queued: "En cola…",
  transcribing: "Transcribiendo…",
  processing: "Procesando…",
  failed: "No se pudo procesar: {error}",
  errTimeout: "el modelo no respondió en {secs} s",
  delete: "Eliminar",
  deleteItem: "Eliminar nota",
  deleteHint: "Eliminar · ⌘⌫",
  edited: "editado {time}",
  copied: "Copiado",
  copyMd: "Copiar como Markdown",
  copyMdHint: "Copiar como Markdown · ⌘C",
  title: "Título",
  descWaiting: "La IA está escribiendo la descripción…",
  description: "Descripción",
  noSpeech: "Silencio: no se reconoció voz",
  resetDesc: "Restaurar descripción de la IA",
  tags: "Etiquetas",
  removeTag: "Quitar etiqueta {name}",
  addTag: "+ etiqueta (T)",
  suggested: "Sugeridas por la IA:",
  newTag: " (nueva)",
  transcript: "Transcripción",
  screenText: "Texto de la captura",
  aiEditable: "Puedes editarlo; la IA no sobrescribirá tu cambio",
  editedByYou: "editado por ti",
  resetAi: "Restaurar versión de la IA",
  waitingAi: "esperando a la IA",
  noAi: "sin IA",
  settings: "Ajustes",
  language: "Idioma",
  systemLang: "Del sistema ({name})",
  models: "Modelos",
  process: "Proceso",
  model: "Modelo",
  state: "Estado",
  idle: "Inactivo",
  noBinary: "binario no encontrado",
  noModelFile: "archivo del modelo no encontrado",
  running: "en marcha · pid {pid}",
  loading: "cargando…",
  unloaded: "descargado",
  idleUnload: "Descargar modelos tras inactividad, min:",
  unloadNow: "Descargar ahora",
  screenRec: "Grabación de pantalla:",
  allowed: "permitida",
  denied: "sin acceso",
  data: "Datos: {dir}",
  showInFinder: "Mostrar en Finder",
  keys: "Teclas",
  kOpen: "abrir Stack",
  kNote: "nota",
  kShot: "captura",
  kVoice: "grabar voz",
  kSelect: "elegir nota",
  kSelectKeys: "↑ ↓ o J K",
  kTags: "etiquetas",
  kCopy: "copiar como Markdown",
  kDelete: "eliminar",
  kSearch: "buscar",
  kSettings: "ajustes",
  yesterday: "ayer {time}",
  voiceRecording: "Grabación de voz",
  level: "Nivel de sonido",
  cancel: "Cancelar",
  cancelHint: "Cancelar (esc)",
  save: "Guardar",
  saveHint: "Guardar (↵)",
  qaPlaceholder: "¿Qué quieres recordar?",
  qaHint: "↵ guardar · ⇧↵ nueva línea · esc",
  empty_note: "La nota está vacía",
};

const DICT: Record<Lang, Record<Key, string>> = { en, ru, es };

/** Supported language for a BCP 47 tag, English otherwise. */
export function pickLang(tag: string | undefined): Lang {
  const base = (tag ?? "").toLowerCase().split(/[-_]/)[0];
  return (LANGS as string[]).includes(base) ? (base as Lang) : "en";
}

let current: Lang = pickLang(typeof navigator !== "undefined" ? navigator.language : undefined);
const subscribers = new Set<() => void>();

export const getLang = () => current;

export function setLang(lang: Lang) {
  if (lang === current) return;
  current = lang;
  subscribers.forEach((f) => f());
}

export function t(key: Key, vars?: Record<string, string | number>): string {
  let s = DICT[current][key] ?? en[key];
  if (vars) for (const [k, v] of Object.entries(vars)) s = s.replace(`{${k}}`, () => String(v));
  return s;
}

/** Message for a backend error: a known code is translated, anything else shown as is. */
export function errorText(e: unknown): string {
  const raw = String(e);
  const timeout = /^timeout:(\d+)$/.exec(raw);
  if (timeout) return t("errTimeout", { secs: timeout[1] });
  return raw === "empty_note" ? t(raw) : raw;
}

/** Re-renders the component when the language changes; returns `t`. */
export function useT() {
  const [, bump] = useReducer((n: number) => n + 1, 0);
  useEffect(() => {
    subscribers.add(bump);
    return () => {
      subscribers.delete(bump);
    };
  }, []);
  return t;
}
