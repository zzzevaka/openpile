import { api, isUsed, Status } from "./api";
import { downloadLabel, useDownload } from "./download";
import { fmtSize } from "./format";
import { useT } from "./i18n";

/** Default models, with the projector; the exact size shows up once the download starts. */
const SIZES: Record<string, number> = { "llama-server": 6.19e9, "whisper-server": 0.57e9 };

/**
 * While the models are missing: notes are kept as they are, and here is how to
 * get the AI or to do without it. Hidden when there is nothing to decide.
 */
export function ModelSetup({ status, onDone, onSettings }: { status: Status; onDone: () => void; onSettings: () => void }) {
  const t = useT();
  const missing = status.runtimes.filter((r) => !r.model_present && isUsed(r, status));
  const shown = missing.length > 0;
  const { download, active, refresh } = useDownload(shown);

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

  if (download && active) {
    return (
      <div className="banner" role="status">
        {downloadLabel(download)}
        <progress value={download.done} max={download.total || 1} />
        <button onClick={() => api.cancelDownload().then(refresh)}>{t("cancel")}</button>
      </div>
    );
  }
  const size = fmtSize(missing.reduce((sum, r) => sum + (SIZES[r.name] ?? 0), 0));
  const links: Record<string, React.ReactNode> = {
    "{download}": <button key="d" className="link" onClick={start}>{t("downloadModels", { size })}</button>,
    "{settings}": <button key="s" className="link" onClick={onSettings}>{t("setupSettings")}</button>,
  };
  return (
    <div className="banner">
      <span>
        {download && `${downloadLabel(download)}. `}
        {t("setupModels").split(/(\{\w+\})/).map((part) => links[part] ?? part)}
      </span>
    </div>
  );
}
