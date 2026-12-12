import { useCallback, useEffect, useState } from "react";
import { api, DownloadState } from "./api";
import { fmtSize } from "./format";
import { errorText, t } from "./i18n";

const POLL_MS = 500;

/** The one model download of the app. `watch`: also notice one that starts elsewhere. */
export function useDownload(watch: boolean) {
  const [download, setDownload] = useState<DownloadState | null>(null);
  const refresh = useCallback(async () => setDownload((await api.downloadState()) ?? null), []);
  const active = download !== null && download.phase !== "failed";
  const poll = watch || active;
  useEffect(() => {
    refresh();
    if (!poll) return;
    const timer = setInterval(refresh, POLL_MS);
    return () => clearInterval(timer);
  }, [poll, refresh]);
  return { download, active, refresh };
}

/** "Qwen3VL: 1.2 GB of 6.2 GB", or why it failed. */
export function downloadLabel(d: DownloadState): string {
  const what =
    d.phase === "failed"
      ? errorText(d.error)
      : d.phase === "verifying"
        ? t("verifying")
        : t("progress", { done: fmtSize(d.done), total: fmtSize(d.total) });
  return `${d.label}: ${what}`;
}
