import { useEffect, useState } from "react";
import { AgentAccess, api, isUsed, Language, Profiles, Status, Theme } from "./api";
import { fmtSecs } from "./format";
import { errorText, Key, LANG_NAMES, LANGS, t } from "./i18n";
import { Models } from "./Models";
import { ProfileSettings } from "./Profiles";

export function Settings({ status, profiles, onClose }: { status: Status; profiles: Profiles | null; onClose: () => void }) {
  return (
    <div className="detail-inner">
      <div className="d-actions">
        <h2 className="h2">{t("settings")}</h2>
        <div className="grow" />
        <button onClick={onClose}>{t("close")}</button>
      </div>
      <LanguagePicker />
      <ThemePicker />
      {profiles && (
        <>
          <h3 className="h3">{t("profiles")}</h3>
          <ProfileSettings data={profiles} />
        </>
      )}
      <h3 className="h3">{t("models")}</h3>
      <Models screenshots={status.process_screenshots} audio={status.process_audio} />
      <table className="models">
        <thead>
          <tr>
            <th>{t("process")}</th>
            <th>{t("model")}</th>
            <th>{t("state")}</th>
            <th>{t("idle")}</th>
          </tr>
        </thead>
        <tbody>
          {status.runtimes.filter((r) => isUsed(r, status)).map((r) => (
            <tr key={r.name}>
              <td>
                <code>{r.name}</code>
                {!r.binary && <div className="err small">{t("noBinary")}</div>}
              </td>
              <td>
                {r.model}
                {!r.model_present && <div className="err small">{t("noModelFile")}</div>}
              </td>
              <td>
                <span className={"dot " + (r.state === "running" ? "green" : r.state === "starting" ? "amber" : "gray")} />{" "}
                {r.state === "running" ? t("running", { pid: r.pid ?? "…" }) : r.state === "starting" ? t("loading") : t("unloaded")}
                {r.last_error && <div className="err small">{r.last_error}</div>}
              </td>
              <td>{r.idle_secs != null ? fmtSecs(r.idle_secs) : "—"}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="settings-row">
        <button onClick={() => api.stopRuntimes()}>{t("unloadNow")}</button>
      </div>
      <div className="settings-row">
        <span>
          {t("screenRec")}{" "}
          {status.screen_permission ? <b className="ok">{t("allowed")}</b> : <b className="err">{t("denied")}</b>}
        </span>
        {!status.screen_permission && <button onClick={() => api.openPermissionSettings("screen")}>{t("openSettings")}</button>}
      </div>
      <div className="settings-row">
        <span className="muted small">{t("data", { dir: status.data_dir })}</span>
        <button onClick={() => api.revealDataDir()}>{t("showInFinder")}</button>
      </div>
      <AgentSettings />
      <h3 className="h3">{t("keys")}</h3>
      <dl className="hotkeys">
        <dt>Ctrl+Option+Space</dt><dd>{t("kOpen")}</dd>
        <dt>Ctrl+Option+T</dt><dd>{t("kNote")}</dd>
        <dt>Ctrl+Option+S</dt><dd>{t("kShot")}</dd>
        <dt>Ctrl+Option+R</dt><dd>{t("kVoice")}</dd>
        <dt>{t("kSelectKeys")}</dt><dd>{t("kSelect")}</dd>
        <dt>T</dt><dd>{t("kTags")}</dd>
        <dt>⌘C</dt><dd>{t("kCopy")}</dd>
        <dt>⌘⌫</dt><dd>{t("kDelete")}</dd>
        <dt>⌘F</dt><dd>{t("kSearch")}</dd>
        <dt>⌘,</dt><dd>{t("kSettings")}</dd>
      </dl>
    </div>
  );
}

/** "System" or a fixed language; the backend tells every window about the change. */
function LanguagePicker() {
  const [lang, setLanguage] = useState<Language | null>(null);
  useEffect(() => {
    api.getLanguage().then((l) => l && setLanguage(l));
  }, []);
  if (!lang) return null;
  return (
    <div className="settings-row">
      <label>
        {t("language")}{" "}
        <select
          value={lang.setting}
          onChange={(e) => {
            const setting = e.target.value;
            setLanguage({ ...lang, setting });
            api.setLanguage(setting);
          }}
        >
          <option value="system">{t("systemLang", { name: LANG_NAMES[lang.system] })}</option>
          {LANGS.map((l) => (
            <option key={l} value={l}>
              {LANG_NAMES[l]}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}

const THEMES: Record<Theme, Key> = { system: "themeSystem", light: "themeLight", dark: "themeDark" };

/** The backend changes the appearance of every window, so nothing else reacts here. */
function ThemePicker() {
  const [theme, setTheme] = useState<Theme | null>(null);
  useEffect(() => {
    api.getTheme().then((v) => v && setTheme(v));
  }, []);
  if (!theme) return null;
  return (
    <div className="settings-row">
      <label>
        {t("theme")}{" "}
        <select
          value={theme}
          onChange={(e) => {
            const next = e.target.value as Theme;
            setTheme(next);
            api.setTheme(next);
          }}
        >
          {(Object.keys(THEMES) as Theme[]).map((v) => (
            <option key={v} value={v}>
              {t(THEMES[v])}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}

/** Switch of the MCP server and how to connect each agent app to it. */
function AgentSettings() {
  const [access, setAccess] = useState<AgentAccess | null>(null);
  const [clientId, setClientId] = useState("claude-desktop");
  const [copied, setCopied] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    api.agentAccess().then((a) => a && setAccess(a));
  }, []);
  if (!access) return null;
  const client = access.clients.find((c) => c.id === clientId) ?? access.clients[0];
  return (
    <>
      <h3 className="h3">{t("agents")}</h3>
      <div className="settings-row">
        <label>
          <input
            type="checkbox"
            checked={access.on}
            onChange={(e) => {
              setAccess({ ...access, on: e.target.checked });
              api.setAgentAccess(e.target.checked);
            }}
          />{" "}
          {t("agentAccess")}
        </label>
      </div>
      {access.on && client && (
        <>
          <div className="settings-row">
            <label>
              {t("agentClient")}{" "}
              <select
                value={client.id}
                onChange={(e) => {
                  setClientId(e.target.value);
                  setError(null);
                }}
              >
                {access.clients.map((c) => (
                  <option key={c.id} value={c.id}>
                    {c.name}
                  </option>
                ))}
              </select>
            </label>
          </div>
          {client.kind === "install" ? (
            <div className="settings-row">
              <button onClick={() => api.installInClaudeDesktop().then(() => setError(null), (e) => setError(errorText(e)))}>
                {t("agentInstall")}
              </button>
            </div>
          ) : (
            <>
              <p className="muted small">
                {client.kind === "command" ? t("agentCommand") : client.file ? t("agentFile", { file: client.file }) : t("agentConfig")}
              </p>
              <div className="settings-row">
                <code className="command">{client.text}</code>
                <button
                  onClick={async () => {
                    await navigator.clipboard.writeText(client.text);
                    setCopied(true);
                    setTimeout(() => setCopied(false), 1200);
                  }}
                >
                  {copied ? t("copied") : t("copy")}
                </button>
              </div>
            </>
          )}
          {error && <p className="err small">{error}</p>}
        </>
      )}
    </>
  );
}
