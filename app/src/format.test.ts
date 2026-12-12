import { describe, expect, it } from "vitest";
import type { Item } from "./api";
import { dateTimeLabel, displayTitle, fmtSecs, kindLabel, timeLabel, toMarkdown } from "./format";
import { setLang } from "./i18n";

setLang("ru");

const item = (over: Partial<Item> = {}): Item => ({
  id: "1",
  kind: "text",
  created_at: 0,
  updated_at: 0,
  title: "Позвонить в банк",
  title_source: "ai",
  description: "Уточнить лимит",
  description_source: "ai",
  content_text: "позвонить в банк",
  attachment_path: null,
  transcript: null,
  image_text: null,
  tags: [{ id: "t", name: "личное дело" }],
  suggested_tags: [],
  job_status: "completed",
  job_error: null, reminder: null,
  ...over,
});

describe("fmtSecs", () => {
  it("pads seconds", () => {
    expect(fmtSecs(0)).toBe("0:00");
    expect(fmtSecs(65)).toBe("1:05");
    expect(fmtSecs(900)).toBe("15:00");
  });
});

describe("timeLabel", () => {
  const now = new Date(2026, 11, 12, 15, 0);
  it("shows only time for today", () => {
    expect(timeLabel(new Date(2026, 11, 12, 9, 5).getTime(), now)).toBe("09:05");
  });
  it("says вчера for yesterday", () => {
    expect(timeLabel(new Date(2026, 11, 11, 23, 59).getTime(), now)).toBe("вчера 23:59");
  });
  it("shows the date for older items", () => {
    expect(timeLabel(new Date(2026, 10, 3, 8, 0).getTime(), now)).toMatch(/^3 нояб?\.? 08:00$/);
  });
});

describe("toMarkdown", () => {
  it("renders title, description, tags and text", () => {
    expect(toMarkdown(item())).toBe(
      "## Позвонить в банк\n\nУточнить лимит\n\n#личное-дело\n\nпозвонить в банк\n",
    );
  });
  it("quotes transcripts and links attachments", () => {
    const md = toMarkdown(
      item({
        kind: "audio",
        description: "",
        tags: [],
        content_text: null,
        transcript: "строка 1\nстрока 2",
        attachment_path: "/Users/me/Library/Application Support/a.wav",
      }),
    );
    expect(md).toContain("> строка 1\n> строка 2");
    expect(md).toContain("![](file:///Users/me/Library/Application%20Support/a.wav)");
  });
});

describe("kindLabel", () => {
  it("is Russian", () => expect(kindLabel("screenshot")).toBe("Скриншот"));
  it("labels an untitled item with its kind and time", () => {
    const at = new Date(2026, 11, 12, 14, 5).getTime();
    expect(displayTitle(item({ kind: "screenshot", title: "", created_at: at }))).toMatch(/^Скриншот, 12 дек.*14:05$/);
    expect(displayTitle(item())).toBe("Позвонить в банк");
  });
});

it("another year is named, the current one is not", () => {
  const now = new Date(2026, 11, 12);
  expect(dateTimeLabel(new Date(2028, 0, 5, 9, 0).getTime(), now)).toMatch(/2028/);
  expect(dateTimeLabel(new Date(2026, 0, 5, 9, 0).getTime(), now)).not.toMatch(/2026/);
  expect(timeLabel(new Date(2025, 0, 5, 9, 0).getTime(), now)).toMatch(/2025/);
});
