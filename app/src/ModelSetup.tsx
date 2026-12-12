import { useCallback, useEffect, useState } from "react";
import { api, DownloadState, Status } from "./api";
import { fmtSize } from "./format";
import { errorText, useT } from "./i18n";

/** Default models, with the projector; the exact size shows up once the download starts. */
const SIZES: Record<string, number> = { "llama-server": 6.19e9, "whisper-server": 0.57e9 };

/** First run: offers the models the app cannot work without. Hidden when they are there. */
export function ModelSetup({ status, onDone }: { status: Status; onDone: () => void }) {
  const t = useT();
  const [download, setDownload] = useState<DownloadState | null>(null);
  const missing = status.runtimes.filter(
    (r) => !r.model_present && (r.name !== "whisper-server" || status.process_audio),
  );
  const shown = missing.length > 0;

  const refresh = useCallback(async () => setDownload((await api.downloadState()) ?? null), []);
  useEffect(() => {
    if (!shown) return;
    refresh();
    const timer = setInterval(refresh, 1000);
    return () => clearInterval(timer);
  }, [shown, refresh]);

  if (!shown) return null;

  const start = () => {
    // Errors are in the download state.
    const done = api.downloadDefaultModels();
    refresh();
    done.catch(() => {}).finally(() => {
      refresh();
      onDone();
    });
  };

  if (download && download.phase !== "failed") {
    return (
      <div className="banner" role="status">
        {download.label}:{" "}
        {download.phase === "verifying"
          ? t("verifying")
          : t("progress", { done: fmtSize(download.done), total: fmtSize(download.total) })}
        <progress value={download.done} max={download.total || 1} />
        <button onClick={() => api.cancelDownload().then(refresh)}>{t("cancel")}</button>
      </div>
    );
  }
  const size = fmtSize(missing.reduce((sum, r) => sum + (SIZES[r.name] ?? 0), 0));
  return (
    <div className="banner">
      {download ? `${download.label}: ${errorText(download.error)}` : t("setupModels", { size })}
      <button onClick={start}>{t("downloadModels")}</button>
    </div>
  );
}
