import { useState } from "react";
import { api, Item, Reminder, Repeat, RepeatUnit } from "./api";
import { dateTimeLabel } from "./format";
import { errorText, Key, t } from "./i18n";
import { BellIcon } from "./icons";

const UNITS: RepeatUnit[] = ["hour", "day", "week", "month"];
const EVERY: Record<RepeatUnit, Key> = { hour: "everyHour", day: "everyDay", week: "everyWeek", month: "everyMonth" };
const UNIT: Record<RepeatUnit, Key> = { hour: "unitHour", day: "unitDay", week: "unitWeek", month: "unitMonth" };

function repeatLabel(r: Repeat): string {
  return r.every === 1 ? t(EVERY[r.unit]) : t("everyN", { n: r.every, unit: t(UNIT[r.unit]) });
}

/** "Dec 13, 09:00 · every day"; for a past one-time reminder "Reminded Dec 13, 09:00". */
export function reminderLabel(r: Reminder): string {
  if (r.next_at === null) return t("reminded", { time: dateTimeLabel(new Date(r.start).getTime()) });
  return dateTimeLabel(r.next_at) + (r.repeat ? ` · ${repeatLabel(r.repeat)}` : "");
}

/** Value of a datetime-local input. */
export function toLocalInput(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

function tomorrowMorning(): string {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(9, 0, 0, 0);
  return toLocalInput(d);
}

export function ReminderLine({ reminder, onClick }: { reminder: Reminder; onClick: () => void }) {
  return (
    <button className={"reminder-line" + (reminder.next_at === null ? " past" : "")} onClick={onClick}>
      <BellIcon size={14} />
      {reminderLabel(reminder)}
    </button>
  );
}

export function ReminderEditor({ item, onClose }: { item: Item; onClose: () => void }) {
  const current = item.reminder;
  // A reminder that is over is no starting point for a new one.
  const [start, setStart] = useState(current?.next_at ? current.start : tomorrowMorning());
  const repeat = current?.repeat ?? null;
  const [mode, setMode] = useState<"never" | "custom" | RepeatUnit>(
    !repeat ? "never" : repeat.every === 1 ? repeat.unit : "custom",
  );
  const [every, setEvery] = useState(String(repeat && repeat.every > 1 ? repeat.every : 2));
  const [unit, setUnit] = useState<RepeatUnit>(repeat?.unit ?? "day");
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    const n = Number(every);
    if (!start || (mode === "custom" && !(Number.isInteger(n) && n >= 1 && n <= 999))) {
      return setError(t("reminder_invalid"));
    }
    try {
      await api.setReminder(
        item.id,
        start,
        mode === "never" ? null : mode === "custom" ? { every: n, unit } : { every: 1, unit: mode },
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
      <input type="datetime-local" value={start} onChange={(e) => setStart(e.target.value)} aria-label={t("remindAt")} autoFocus />
      <label>
        {t("repeat")}
        <select value={mode} onChange={(e) => setMode(e.target.value as typeof mode)}>
          <option value="never">{t("repeatNever")}</option>
          {UNITS.map((u) => (
            <option key={u} value={u}>{t(EVERY[u])}</option>
          ))}
          <option value="custom">{t("repeatCustom")}</option>
        </select>
      </label>
      {mode === "custom" && (
        <label>
          {t("every")}
          <input type="number" min={1} max={999} value={every} onChange={(e) => setEvery(e.target.value)} />
          <select value={unit} onChange={(e) => setUnit(e.target.value as RepeatUnit)} aria-label={t("repeat")}>
            {UNITS.map((u) => (
              <option key={u} value={u}>{t(UNIT[u])}</option>
            ))}
          </select>
        </label>
      )}
      <button type="submit">{t("save")}</button>
      {current && (
        <button type="button" onClick={() => api.removeReminder(item.id).then(onClose)}>
          {t("removeReminder")}
        </button>
      )}
      <button type="button" onClick={onClose}>{t("cancel")}</button>
      {error && <p className="err small">{error}</p>}
    </form>
  );
}
