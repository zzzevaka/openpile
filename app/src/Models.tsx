import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, DownloadState, ModelKind, Models as ModelList, RemoteFile } from "./api";
import { fmtSize } from "./format";
import { errorText, useT } from "./i18n";
import { TrashIcon } from "./icons";

/** Suggested repositories; any other one with fitting files works too. */
const REPOS: Record<ModelKind, string[]> = {
  llama: [
    "Qwen/Qwen3-VL-8B-Instruct-GGUF",
    "Qwen/Qwen3-VL-4B-Instruct-GGUF",
    "ggml-org/gemma-3-12b-it-GGUF",
    "ggml-org/gemma-3-4b-it-GGUF",
  ],
  whisper: ["ggerganov/whisper.cpp"],
};

/** `screenshots`, `audio`: whether captures of that kind go through AI. */
export function Models({ screenshots, audio }: { screenshots: boolean; audio: boolean }) {
  const t = useT();
  const [download, setDownload] = useState<DownloadState | null>(null);

  const refresh = useCallback(async () => setDownload((await api.downloadState()) ?? null), []);
  useEffect(() => {
    refresh();
  }, [refresh]);
  const active = download !== null && download.phase !== "failed";
  useEffect(() => {
    if (!active) return;
    const timer = setInterval(refresh, 500);
    return () => clearInterval(timer);
  }, [active, refresh]);

  return (
    <>
      <ProcessingSwitch kind="screenshot" on={screenshots} label={t("processScreenshots")} />
      <ProcessingSwitch kind="audio" on={audio} label={t("processAudio")} />
      <ModelPicker kind="llama" title={screenshots ? t("modelCards") : t("modelCardsText")} busy={active} onDownload={refresh} />
      {audio && <ModelPicker kind="whisper" title={t("modelSpeech")} busy={active} onDownload={refresh} />}
      {download && (
        <div className="settings-row" role="status">
          <span className={download.phase === "failed" ? "err" : undefined}>
            {download.label}:{" "}
            {download.phase === "failed"
              ? errorText(download.error)
              : download.phase === "verifying"
                ? t("verifying")
                : t("progress", { done: fmtSize(download.done), total: fmtSize(download.total) })}
          </span>
          {download.phase === "downloading" && <progress value={download.done} max={download.total || 1} />}
          <button onClick={() => api.cancelDownload().then(refresh)}>
            {download.phase === "failed" ? t("close") : t("cancel")}
          </button>
        </div>
      )}
    </>
  );
}

function ProcessingSwitch({ kind, on, label }: { kind: "screenshot" | "audio"; on: boolean; label: string }) {
  return (
    <div className="settings-row">
      <label>
        <input type="checkbox" checked={on} onChange={(e) => api.setProcessing(kind, e.target.checked)} /> {label}
      </label>
    </div>
  );
}

function ModelPicker({
  kind,
  title,
  busy,
  onDownload,
}: {
  kind: ModelKind;
  title: string;
  busy: boolean;
  onDownload: () => void;
}) {
  const t = useT();
  const [models, setModels] = useState<ModelList | null>(null);
  const [confirm, setConfirm] = useState<string | null>(null);
  const [repo, setRepo] = useState(REPOS[kind][0]);
  // Files belong to the repo they were found in, not to what is typed now.
  const [found, setFound] = useState<{ repo: string; files: RemoteFile[] } | null>(null);
  const [file, setFile] = useState("");
  const [searching, setSearching] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => setModels((await api.listModels(kind)) ?? null), [kind]);
  useEffect(() => {
    load();
    const sub = listen("models-changed", load);
    return () => {
      sub.then((f) => f());
    };
  }, [load]);

  const run = async (action: () => Promise<unknown>) => {
    setError(null);
    try {
      await action();
    } catch (e) {
      setError(errorText(e));
    }
  };

  const find = () =>
    run(async () => {
      setFound(null);
      setSearching(true);
      try {
        const files = await api.hfFiles(kind, repo);
        setFound({ repo, files });
        setFile((files.find((f) => /q4_k_m/i.test(f.path)) ?? files[0]).path);
      } finally {
        setSearching(false);
      }
    });

  const start = () => {
    if (!found) return;
    // The call lasts as long as the download; its errors are in the download state.
    const done = api.downloadModel(kind, found.repo, file);
    onDownload();
    setFound(null);
    done.catch(() => {}).finally(onDownload);
  };

  const remove = (id: string) => {
    if (confirm !== id) return setConfirm(id);
    setConfirm(null);
    run(() => api.deleteModel(kind, id));
  };

  return (
    <fieldset className="model-group">
      <legend className="label">{title}</legend>
      {models?.installed.map((m) => (
        <div className="model-row" key={m.file}>
          <label title={m.file}>
            <input
              type="radio"
              name={`model-${kind}`}
              checked={m.file === models.active}
              onChange={() => run(() => api.selectModel(kind, m.file))}
            />{" "}
            {m.label} <span className="muted small">{fmtSize(m.size)}</span>
          </label>
          {m.file !== models.active &&
            (confirm === m.file ? (
              <button className="danger" onClick={() => remove(m.file)} onBlur={() => setConfirm(null)} autoFocus>
                {t("deleteModelConfirm")}
              </button>
            ) : (
              <button
                className="icon-btn danger-icon"
                onClick={() => remove(m.file)}
                title={t("deleteModel")}
                aria-label={`${t("deleteModel")}: ${m.label}`}
              >
                <TrashIcon />
              </button>
            ))}
        </div>
      ))}
      {models && !models.installed.length && <p className="muted small">{t("noModels")}</p>}
      <form
        className="settings-row"
        onSubmit={(e) => {
          e.preventDefault();
          find();
        }}
      >
        <input
          className="hf-repo"
          list={`repos-${kind}`}
          value={repo}
          onChange={(e) => {
            setRepo(e.target.value);
            setFound(null);
          }}
          aria-label={`${t("hfRepo")}: ${title}`}
          placeholder="owner/repo"
          spellCheck={false}
        />
        <datalist id={`repos-${kind}`}>
          {REPOS[kind].map((r) => (
            <option key={r} value={r} />
          ))}
        </datalist>
        <button type="submit" disabled={searching || !repo.trim()}>
          {searching ? t("loading") : t("findFiles")}
        </button>
      </form>
      {found && (
        <div className="settings-row">
          <select className="hf-file" value={file} onChange={(e) => setFile(e.target.value)} aria-label={t("modelFile")}>
            {found.files.map((f) => (
              <option key={f.path} value={f.path}>
                {f.path} · {fmtSize(f.size)}
              </option>
            ))}
          </select>
          <button onClick={start} disabled={busy}>
            {t("download")}
          </button>
        </div>
      )}
      {error && <p className="err small">{error}</p>}
    </fieldset>
  );
}
