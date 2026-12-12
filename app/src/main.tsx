import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Stack } from "./Stack";
import { QuickAdd } from "./QuickAdd";
import "./styles.css";

const label = getCurrentWindow().label;
document.body.dataset.window = label;

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>{label === "quickadd" ? <QuickAdd /> : <Stack />}</React.StrictMode>,
);
