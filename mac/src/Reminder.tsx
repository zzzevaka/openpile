import { useEffect, useRef, useState } from "react";
import { api, Item, Reminder, Repeat, RepeatUnit } from "./api";
import { dateTimeLabel } from "./format";
import { errorText, Key, t } from "./i18n";
import { BellIcon } from "./icons";

const UNITS: RepeatUnit[] = ["minute", "hour", "day", "week", "month"];
/** Offered as "every …"; every minute is nobody's wish. */
const PRESETS: RepeatUnit[] = UNITS.filter((u) => u !== "minute");
const EVERY: Record<RepeatUnit, Key> = { minute: "everyMinute", hour: "everyHour", day: "everyDay", week: "everyWeek", month: "everyMonth" };
const UNIT: Record<RepeatUnit, Key> = { minute: "unitMinute", hour: "unitHour", day: "unitDay", week: "unitWeek", month: "unitMonth" };

function repeatLabel(r: Repeat): string {
  return r.every === 1 ? t(EVERY[r.unit]) : t("everyN", { n: r.every, unit: t(UNIT[r.unit]) });
}

/** "Dec 13, 09:00 · every day"; for a past one-time reminder "Reminded Dec 13, 09:00". */
export function reminderLabel(r: Reminder): string {
  if (r.next_at === null) return t("reminded", { time: dateTimeLabel(new Date(r.start).getTime()) });
  return dateTimeLabel(r.next_at) + (r.repeat ? ` · ${repeatLabel(r.repeat)}` : "");
}

type DelayUnit = "minute" | "hour" | "day";
const DELAY: Record<DelayUnit, Key> = { minute: "inMinutes", hour: "inHours", day: "inDays" };

/** Local time for the backend, with seconds: "in 15 minutes" is exactly that. */
export function inDelay(n: number, unit: DelayUnit, now: Date = new Date()): string {
  const d = new Date(now);
  if (unit === "day") d.setDate(d.getDate() + n);
  else d.setTime(d.getTime() + n * (unit === "hour" ? 3_600_000 : 60_000));
  const p = (v: number) => String(v).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

/** Number from a text field, or null if it is not a whole one from 1 to 999. */
function count(text: string): number | null {
  const n = Number(text);
  return Number.isInteger(n) && n >= 1 && n <= 999 ? n : null;
}

export function ReminderLine({ reminder, onClick }: { reminder: Reminder; onClick: () => void }) {
  return (
    <button className={"reminder-line" + (reminder.next_at === null ? " past" : "")} onClick={onClick}>
      <BellIcon size={14} />
      {reminderLabel(reminder)}
    </button>
  );
}

/** Bell with its dropdown: when, how often, or an exact date instead. */
export function ReminderMenu({ item, open, onToggle }: { item: Item; open: boolean; onToggle: (open: boolean) => void }) {
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const outside = (e: MouseEvent) => {
      if (!root.current?.contains(e.target as Node)) onToggle(false);
    };
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
  }, [open, onToggle]);

  return (
    <div
      className="reminder-menu"
      ref={root}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open) return;
        e.stopPropagation();
        onToggle(false);
      }}
    >
      <button
        className={"icon-btn" + (open ? " on" : "")}
        onClick={() => onToggle(!open)}
        title={t("remindMe")}
        aria-label={t("remindMe")}
        aria-expanded={open}
      >
        <BellIcon />
      </button>
      {open && <ReminderEditor item={item} onClose={() => onToggle(false)} />}
    </div>
  );
}

function ReminderEditor({ item, onClose }: { item: Item; onClose: () => void }) {
  const current = item.reminder;
  // An exact date is shown for a reminder that is set; one that is over is no starting point.
  const [date, setDate] = useState<string | null>(current?.next_at ? current.start.slice(0, 16) : null);
  const [amount, setAmount] = useState("1");
  const [delayUnit, setDelayUnit] = useState<DelayUnit>("hour");
  const repeat = current?.repeat ?? null;
  const [mode, setMode] = useState<"never" | "custom" | RepeatUnit>(
    !repeat ? "never" : repeat.every === 1 && PRESETS.includes(repeat.unit) ? repeat.unit : "custom",
  );
  const [every, setEvery] = useState(String(repeat && mode === "custom" ? repeat.every : 2));
  const [unit, setUnit] = useState<RepeatUnit>(repeat?.unit ?? "day");
  const [error, setError] = useState<string | null>(null);
  const dateInput = useRef<HTMLInputElement>(null);
  const openPicker = useRef(false);

  useEffect(() => {
    if (date === null || !openPicker.current) return;
    openPicker.current = false;
    dateInput.current?.focus();
    try {
      dateInput.current?.showPicker();
    } catch {
      // Not allowed or not supported: the field itself works too.
    }
  }, [date]);

  /** The date field starts from the delay chosen so far. */
  const pickDate = () => {
    openPicker.current = true;
    setError(null);
    setDate(inDelay(count(amount) ?? 1, delayUnit).slice(0, 16));
  };

  const save = async () => {
    const delay = count(amount);
    const n = count(every);
    if ((date === null && delay === null) || date === "" || (mode === "custom" && n === null)) {
      return setError(t("reminder_invalid"));
    }
    // An untouched date keeps the seconds it was set with.
    const start = date === null ? inDelay(delay!, delayUnit) : current?.start.startsWith(date) ? current.start : date;
    try {
      await api.setReminder(
        item.id,
        start,
        mode === "never" ? null : mode === "custom" ? { every: n!, unit } : { every: 1, unit: mode },
      );
      onClose();
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <form
      className="reminder"
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      {date === null ? (
        <div className="reminder-row">
          {t("remindIn")}
          <input
            type="number"
            min={1}
            max={999}
            value={amount}
            onChange={(e) => setAmount(e.target.value)}
            onFocus={(e) => e.target.select()}
            aria-label={t("remindAmount")}
            autoFocus
          />
          <select value={delayUnit} onChange={(e) => setDelayUnit(e.target.value as DelayUnit)} aria-label={t("remindIn")}>
            {(Object.keys(DELAY) as DelayUnit[]).map((u) => (
              <option key={u} value={u}>{t(DELAY[u])}</option>
            ))}
          </select>
        </div>
      ) : (
        <input
          ref={dateInput}
          type="datetime-local"
          value={date}
          onChange={(e) => setDate(e.target.value)}
          aria-label={t("remindAt")}
        />
      )}
      <label className="reminder-row">
        {t("repeat")}
        <select value={mode} onChange={(e) => setMode(e.target.value as typeof mode)}>
          <option value="never">{t("repeatNever")}</option>
          {PRESETS.map((u) => (
            <option key={u} value={u}>{t(EVERY[u])}</option>
          ))}
          <option value="custom">{t("repeatCustom")}</option>
        </select>
      </label>
      {mode === "custom" && (
        <div className="reminder-row">
          {t("every")}
          <input type="number" min={1} max={999} value={every} onChange={(e) => setEvery(e.target.value)} aria-label={t("every")} />
          <select value={unit} onChange={(e) => setUnit(e.target.value as RepeatUnit)} aria-label={t("repeat")}>
            {UNITS.map((u) => (
              <option key={u} value={u}>{t(UNIT[u])}</option>
            ))}
          </select>
        </div>
      )}
      {date === null ? (
        <button type="button" onClick={pickDate}>{t("pickDate")}</button>
      ) : (
        <button type="button" onClick={() => setDate(null)}>{t("pickDelay")}</button>
      )}
      {error && <p className="err small">{error}</p>}
      <div className="reminder-actions">
        {current && (
          <button type="button" className="danger" onClick={() => api.removeReminder(item.id).then(onClose)}>
            {t("removeReminder")}
          </button>
        )}
        <span className="grow" />
        <button type="submit" className="primary">{t("save")}</button>
      </div>
    </form>
  );
}
