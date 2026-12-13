import React from "react";
import ReactDOM from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Stack } from "./Stack";
import { Comment } from "./Comment";
import { QuickAdd } from "./QuickAdd";
import { Recorder } from "./Recorder";
import { api } from "./api";
import { setLang } from "./i18n";
import "./styles.css";

const label = getCurrentWindow().label;
document.body.dataset.window = label;

async function syncLanguage() {
  try {
    const { resolved } = await api.getLanguage();
    setLang(resolved);
    document.documentElement.lang = resolved;
  } catch (e) {
    console.error("language", e);
  }
}

listen("language-changed", syncLanguage);

// Language first, so the window never flashes in another one.
syncLanguage().then(() => {
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      {label === "quickadd" ? <QuickAdd /> : label === "recorder" ? <Recorder /> : label === "comment" ? <Comment /> : <Stack />}
    </React.StrictMode>,
  );
});
