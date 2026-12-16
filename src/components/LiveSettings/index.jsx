import { useEffect, useState } from "react";
import { useT } from "@i18n";
import { Button, LinkButton, Segmented, Select, Switch, TextField } from "@components/shared";
import { api } from "@utils/api";
import { notifySummarySource } from "@hooks/useSummarySource";
import { MIC_MODES, consented, setConsent, LISTEN } from "@utils/liveCloud";
import styles from "./styles.module.css";

/** Gemini credentials are shared with summaries. Editing here never changes the summary engine. */
export default function LiveSettings({ lane, micMode = "standard", onMicMode, mix, onMix, mixer, devices, subtitles, busy, onEngine, onChange }) {
  const t = useT();
  const [apps, setApps] = useState([]);
  const refreshApps = () => api.liveSources().then(setApps).catch(() => setApps([]));
  useEffect(() => {
    if (lane.cloud && lane.direction === LISTEN && !busy) void refreshApps();
  }, [lane.cloud, lane.direction, busy]);
  const [key, setKey] = useState("");
  const [saved, setSaved] = useState(null);
  const [editing, setEditing] = useState(false);
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [allowed, setAllowed] = useState(() => consented(lane.direction, mix?.sourceApp));
  useEffect(() => {
    setAllowed(consented(lane.direction, mix?.sourceApp));
  }, [lane.direction, mix?.sourceApp, busy]);
  useEffect(() => {
    if (!lane.cloud) return;
    let active = true;
    const refresh = () => api.liveKeyStatus().then((on) => active && setSaved(on)).catch(() => active && setError(t("app.cloud.keyError")));
    refresh();
    return () => { active = false; };
  }, [lane.cloud]);
  const update = async (remove) => {
    setPending(true);
    setError("");
    try {
      if (remove) await api.summaryKeyClear("gemini");
      else await api.summaryKeySet("gemini", key.trim());
      setKey("");
      setEditing(false);
      setSaved(await api.liveKeyStatus());
      notifySummarySource();
    } catch {
      setError(t(remove ? "app.cloud.keyError" : "app.cloud.saveError"));
    } finally {
      setPending(false);
    }
  };
  return (
    <div className={styles.panel}>
      <h4>{t("app.cloud.engine")}</h4>
      <Segmented
        value={lane.cloud ? "gemini" : "local"}
        onChange={(engine) => { setKey(""); onEngine(engine === "gemini"); }}
        options={["local", "gemini"].map((value) => ({ value, label: t("app.cloud." + value), disabled: busy || pending }))}
      />
      {lane.cloud && <>
        <section className={styles.group}>
          <div className={styles.row}>
            <h4>{t("app.cloud.mixer")}</h4>
            {lane.direction === LISTEN && (
              <Switch checked={lane.speak} disabled={busy} label={t("app.cloud.play")} onChange={(speak) => onChange({ speak })} />
            )}
          </div>
          {mixer}
        </section>
        <section className={styles.group}>
          <h4>{t(lane.direction === LISTEN ? "app.cloud.audioSource" : "app.cloud.microphone")}</h4>
          {devices}
          {lane.direction === LISTEN ? <>
            <div className={styles.row}>
              <span>{t("app.cloud.from")}</span>
              <LinkButton disabled={busy} onClick={refreshApps}>{t("app.cloud.refresh")}</LinkButton>
            </div>
            <Select value={mix.sourceApp} label={t("app.cloud.from")} disabled={busy}
              onChange={(sourceApp) => onMix({ sourceApp })}
              options={[{ value: "", label: t("app.cloud.all") },
                ...[...new Set([...apps, mix.sourceApp])].filter(Boolean).map((value) => ({ value, label: value }))]} />
            <p>{t("app.cloud.tabs")}</p>
          </> : <>
            <span>{t("app.cloud.micMode")}</span>
            <Select label={t("app.cloud.micMode")} disabled={busy} value={micMode} onChange={onMicMode}
              options={MIC_MODES.map((value) => ({ value, label: t("app.cloud.mode." + value) }))} />
            <p>{t("app.cloud.modeHelp." + micMode)}</p>
            {busy && <p>{t("app.cloud.stopMic")}</p>}
            <p>{t("app.cloud.mic")}</p>
          </>}
        </section>
        <div className={styles.group}>{subtitles}</div>
        <details className={styles.advanced} open={saved === "none" || Boolean(error)}>
          <summary>{t("app.cloud.advanced")} <span>{t("app.cloud.advancedHint")}</span></summary>
          <div className={styles.content}>
            <p>{t("app.cloud.shared")}</p>
            {saved && saved !== "none" && !editing ? (
              <div className={styles.row}>
                <strong>{t(saved === "env" ? "app.cloud.env" : "app.cloud.saved")}</strong>
                <LinkButton disabled={busy || pending} onClick={() => setEditing(true)}>{t("app.cloud.edit")}</LinkButton>
                {saved === "keychain" && <LinkButton disabled={busy || pending} onClick={() => update(true)}>{t("app.cloud.remove")}</LinkButton>}
              </div>
            ) : (
              <div className={styles.row}>
                <TextField type="password" value={key} onChange={setKey} disabled={busy || pending} placeholder={t("app.cloud.key")} label={t("app.cloud.key")} />
                <Button busy={pending} disabled={!key.trim() || busy || pending} onClick={() => update(false)}>{t("app.cloud.save")}</Button>
                <LinkButton onClick={() => api.summaryKeyHelp("gemini").catch(() => setError(t("app.cloud.keyError")))}>{t("app.cloud.help")}</LinkButton>
              </div>
            )}
            {error && <p role="alert">{error}</p>}
            <p>{t("app.cloud.voice")}</p>
            <p>{t("app.cloud.price")}</p>
            {allowed && <LinkButton disabled={busy} onClick={() => { setConsent(lane.direction, false); setAllowed(false); }}>{t("app.cloud.revoke")}</LinkButton>}
          </div>
        </details>
      </>}
    </div>
  );
}
