import { expect, it } from "vitest";
import { errorText, LANGS, pickLang, setLang, t } from "./i18n";

it("picks a supported language, English otherwise", () => {
  expect(pickLang("ru-RU")).toBe("ru");
  expect(pickLang("es_419")).toBe("es");
  expect(pickLang("de-DE")).toBe("en");
  expect(pickLang(undefined)).toBe("en");
});

it("fills variables and translates backend error codes", () => {
  for (const l of LANGS) {
    setLang(l);
    expect(t("data", { dir: "/a$&b" })).toContain("/a$&b");
    expect(errorText("timeout:600")).toContain("600");
    expect(errorText("llama-server 500")).toBe("llama-server 500");
  }
});
