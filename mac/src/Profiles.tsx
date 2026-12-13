import { useState } from "react";
import { api, Profile, Profiles } from "./api";
import { errorText, useT } from "./i18n";
import { TrashIcon } from "./icons";

const MANAGE = "manage";

/** Header switcher: every profile has its own stack. */
export function ProfileSwitch({ data, onManage }: { data: Profiles; onManage: () => void }) {
  const t = useT();
  return (
    <select
      className="profile-switch"
      aria-label={t("profile")}
      title={t("profile")}
      value={data.active}
      onChange={(e) => {
        // Give the keys back to the list.
        e.target.blur();
        if (e.target.value === MANAGE) onManage();
        else api.selectProfile(e.target.value);
      }}
    >
      {data.profiles.map((p) => (
        <option key={p.id} value={p.id}>
          {p.name}
        </option>
      ))}
      <hr />
      <option value={MANAGE}>{t("manageProfiles")}</option>
    </select>
  );
}

export function ProfileSettings({ data }: { data: Profiles }) {
  const t = useT();
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  const run = async (action: () => Promise<unknown>) => {
    setError(null);
    try {
      await action();
      return true;
    } catch (e) {
      setError(errorText(e));
      return false;
    }
  };

  return (
    <>
      {data.profiles.map((p) => (
        <ProfileRow key={p.id} profile={p} last={data.profiles.length === 1} run={run} />
      ))}
      <form
        className="settings-row"
        onSubmit={async (e) => {
          e.preventDefault();
          if (await run(() => api.createProfile(name))) setName("");
        }}
      >
        <input
          className="text-input"
          value={name}
          maxLength={40}
          onChange={(e) => setName(e.target.value)}
          placeholder={t("newProfile")}
          aria-label={t("newProfile")}
        />
        <button type="submit" disabled={!name.trim()}>
          {t("create")}
        </button>
      </form>
      {error && <p className="err small">{error}</p>}
    </>
  );
}

function ProfileRow({
  profile,
  last,
  run,
}: {
  profile: Profile;
  last: boolean;
  run: (action: () => Promise<unknown>) => Promise<boolean>;
}) {
  const t = useT();
  const [draft, setDraft] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);

  const rename = async () => {
    const next = draft?.trim();
    if (next && next !== profile.name) await run(() => api.renameProfile(profile.id, next));
    setDraft(null);
  };

  return (
    <div className="settings-row profile-row">
      <input
        className="text-input"
        value={draft ?? profile.name}
        maxLength={40}
        onChange={(e) => setDraft(e.target.value)}
        onBlur={rename}
        onKeyDown={(e) => {
          if (e.key === "Enter" && !e.nativeEvent.isComposing) (e.target as HTMLInputElement).blur();
        }}
        aria-label={t("profileName", { name: profile.name })}
      />
      <span className="muted small">{t("itemCount", { n: profile.count })}</span>
      {!last &&
        (confirm ? (
          <button
            className="danger"
            autoFocus
            onBlur={() => setConfirm(false)}
            onClick={() => {
              setConfirm(false);
              run(() => api.deleteProfile(profile.id));
            }}
          >
            {t("deleteProfileConfirm", { n: profile.count })}
          </button>
        ) : (
          <button
            className="icon-btn danger-icon"
            onClick={() => setConfirm(true)}
            title={t("deleteProfile")}
            aria-label={`${t("deleteProfile")}: ${profile.name}`}
          >
            <TrashIcon />
          </button>
        ))}
    </div>
  );
}
