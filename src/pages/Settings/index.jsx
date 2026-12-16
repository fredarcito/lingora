import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import Credits from "@components/Credits";
import Diagnostics from "@components/Diagnostics";
import { MenuButton } from "@components/Sidebar";
import ThemeToggle from "@components/ThemeToggle";
import { api } from "@utils/api";
import { ensureSpeakers, loadMyName, loadNotesLang, loadSaveNotes, loadSpeakers, storeMyName, storeNotesLang, storeSaveNotes, storeSpeakers } from "@utils/notePrefs.js";
import LanguagePicker from "@components/LanguagePicker";
import Storage from "@components/Storage";
import SummarySource from "@components/SummarySource";
import { useSummarySource } from "@hooks/useSummarySource";
import { useTheme } from "@hooks/useTheme.js";
import { LIVE_ENABLED } from "@utils/liveCloud";
import { providerOf } from "@utils/summarySource.js";
import { useT } from "@i18n";
import { LinkButton, PageHeader, Segmented, Select, Switch, TextField, cx } from "@components/shared";
import styles from "./styles.module.css";

/**
 * Settings: what is chosen once and then forgotten. What is changed while translating
 * (subtitles, voice on or off, volume) stays on each lane's card.
 * Each lane's settings arrive already mounted in `lanes` (see
 * `components/LaneSettings`), so its logic is not repeated here.
 * @param {{ lanes: Array<{ key: string, title: string, subtitle: string, content: React.ReactNode }>,
 *   mode: "video" | "call", systemAudio: boolean, recording: boolean, languages: import("@utils/api").LanguageInfo[],
 *   onFixed: () => void, onMenu: () => void }} props
 */
export default function Settings({ lanes, mode, systemAudio, recording, languages, onFixed, onMenu }) {
  const t = useT();
  const [showCredits, setShowCredits] = useState(false);
  const [theme, setTheme] = useTheme();
  const [saveOn, setSaveOn] = useState(loadSaveNotes);
  const [speakersOn, setSpeakersOn] = useState(loadSpeakers);
  const [summaryLang, setSummaryLang] = useState(loadNotesLang);
  const [myName, setMyName] = useState(loadMyName);
  // Whether the files that tell speakers apart are downloaded; null while checking.
  const [speakersReady, setSpeakersReady] = useState(/** @type {boolean | null} */ (null));
  const [version, setVersion] = useState("");
  const { source } = useSummarySource();
  const service = providerOf(source);
  // Bumped after deleting something, so the diagnostics check again and offer to download it.
  const [removals, setRemovals] = useState(0);

  useEffect(() => {
    getVersion()
      .then(setVersion)
      .catch(() => {});
  }, []);

  // Checked again after downloading it from the diagnostics below.
  const checkSpeakers = () =>
    api
      .setupStatus()
      .then((list) => setSpeakersReady(list.find((m) => m.id === "speakers")?.installed ?? false))
      .catch(() => {});
  useEffect(() => {
    checkSpeakers();
  }, []);

  /** @param {boolean} on */
  const changeSave = (on) => {
    setSaveOn(on);
    storeSaveNotes(on);
  };

  /** @param {string} code */
  const changeSummaryLang = (code) => {
    setSummaryLang(code);
    storeNotesLang(code);
  };

  /** @param {boolean} on */
  const changeSpeakers = (on) => {
    setSpeakersOn(on);
    storeSpeakers(on);
    if (on) ensureSpeakers().then(checkSpeakers);
  };

  return (
    <main className={cx("app notes-view", styles.prefsView)}>
      <header className="topbar notes-topbar">
        {/* The title level with the menu and aligned with the sections, like the search box in Notes. */}
        <div className={cx("brand", styles.prefsBrand)}>
          <MenuButton onClick={onMenu} recording={recording} />
          <div className={styles.prefsTitle}>
            <PageHeader title={t("settings.title")} />
          </div>
        </div>
        <div className="topbar-end">
          <ThemeToggle />
        </div>
      </header>

      <div className="notes-scroll">
        <div className="notes-column">
          <section className="prefs-section">
            <div className="prefs-section-head">
              <h2>{t("settings.interface")}</h2>
              <p>{t("settings.interfaceHint")}</p>
            </div>
            <div className="prefs-card">
              <LanguagePicker languages={languages} />
            </div>
          </section>

          <section className="prefs-section">
            <div className="prefs-section-head">
              <h2>{t("settings.appearance")}</h2>
              <p>{t("settings.appearanceHint")}</p>
            </div>
            <div className="prefs-card">
              <div className="prefs-row">
                <span>
                  <strong>{t("settings.themeTitle")}</strong>
                </span>
                <Segmented
                  value={theme}
                  onChange={(v) => setTheme(/** @type {import("@utils/prefs.js").Theme} */ (v))}
                  options={[
                    { value: "system", label: t("settings.theme.system") },
                    { value: "light", label: t("settings.theme.light") },
                    { value: "dark", label: t("settings.theme.dark") },
                  ]}
                />
              </div>
            </div>
          </section>

          {lanes.map((l) => (
            <section key={l.key} className="prefs-section">
              <div className="prefs-section-head">
                <h2>{l.title}</h2>
                <p>{l.subtitle}</p>
              </div>
              <div className="prefs-card">{l.content}</div>
            </section>
          ))}

          <section className="prefs-section">
            <div className="prefs-section-head">
              <h2>{t("settings.notes")}</h2>
              <p>{t("settings.notesHint")}</p>
            </div>
            <div className="prefs-card">
              <label className="prefs-row">
                <span>
                  <strong>{t("settings.myNameTitle")}</strong>
                  <small>
                    {t("settings.myNameHint", { label: myName.trim() ? `${myName.trim()} (${t("notesLib.me")})` : t("notesLib.me") })}
                  </small>
                </span>
                <TextField
                  value={myName}
                  onChange={setMyName}
                  onCommit={() => storeMyName(myName)}
                  label={t("settings.myNameTitle")}
                  placeholder={t("settings.myNamePlaceholder")}
                  maxLength={40}
                />
              </label>
              <label className="prefs-row">
                <span>
                  <strong>{t("settings.saveTitle")}</strong>
                  <small>{t("settings.saveHint")}</small>
                </span>
                <Switch checked={saveOn} onChange={changeSave} />
              </label>
              <label className="prefs-row">
                <span>
                  <strong>{t("settings.speakersTitle")}</strong>
                  <small>
                    {speakersReady === false
                      ? t("settings.speakersMissing")
                      : t("settings.speakersHint")}
                  </small>
                </span>
                <Switch checked={speakersOn && speakersReady !== false} disabled={speakersReady === false} onChange={changeSpeakers} />
              </label>
              <label className="prefs-row">
                <span>
                  <strong>{t("settings.summaryLangTitle")}</strong>
                  <small>{t("settings.summaryLangHint")}</small>
                </span>
                <Select value={summaryLang} onChange={changeSummaryLang} options={languages.map((l) => ({ value: l.code, label: l.name }))} />
              </label>
              <SummarySource />
            </div>
          </section>

          <section className="prefs-section">
            <div className="prefs-section-head">
              <h2>{t("settings.diagnostics")}</h2>
              <p>{t("settings.diagnosticsHint")}</p>
            </div>
            <Diagnostics
              key={removals}
              className={styles.prefsDiagnostics}
              mode={mode}
              systemAudio={systemAudio}
              onFixed={() => {
                onFixed();
                checkSpeakers();
              }}
              expanded
            />
          </section>

          <section className="prefs-section">
            <div className="prefs-section-head">
              <h2>{t("storage.title")}</h2>
              <p>{t("storage.hint")}</p>
            </div>
            <Storage
              recording={recording}
              onRemoved={() => {
                setRemovals((n) => n + 1);
                checkSpeakers();
                onFixed();
              }}
            />
          </section>

          <section className="prefs-section">
            <div className="prefs-section-head">
              <h2>{t("settings.about")}</h2>
            </div>
            <div className={cx("prefs-card", styles.prefsAbout)}>
              <p>
                <strong>Lingora</strong>
                {version && <span> · {t("settings.version", { version })}</span>}
              </p>
              <p className="muted">
                {LIVE_ENABLED ? t(service ? "app.cloud.privacyBoth" : "app.cloud.privacy", {
                  name: service?.custom ? t("summarySource.custom") : service?.name ?? "",
                }) : service
                  ? t("settings.aboutWithKey", { name: service.custom ? t("summarySource.custom") : service.name })
                  : t("settings.aboutPrivate")}
              </p>
              <LinkButton className={styles.prefsCredits} aria-expanded={showCredits} onClick={() => setShowCredits((v) => !v)}>
                {t("credits.title")}
              </LinkButton>
              {showCredits && <Credits />}
            </div>
          </section>
        </div>
      </div>
    </main>
  );
}
