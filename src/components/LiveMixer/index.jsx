import { useT } from "@i18n";
import { MicIcon, Switch, VolumeIcon, WaveIcon } from "@components/shared";
import styles from "./styles.module.css";

function Level({ label, icon, value, max, step, disabled, change }) {
  const percent = Math.round(value * 100) + "%";
  return (
    <label className={styles.level} data-muted={disabled || value === 0}>
      <span className={styles.caption}>
        {icon}{label}
        <span className={styles.value}>{percent}</span>
      </span>
      <input type="range" min="0" max={max} step={step} value={value} disabled={disabled}
        aria-label={label} aria-valuetext={percent} style={{ "--fill": value / max * 100 + "%" }}
        onChange={(e) => change(Number(e.target.value))} />
    </label>
  );
}

export default function LiveMixer({ outgoing, mix, onMix, volume, onVolume }) {
  const t = useT();
  const original = mix.only ? 0 : mix.original;
  const sent = original > 0
    ? (volume > 0 ? "sendBoth" : "sendOriginal")
    : (volume > 0 ? "sendTranslation" : "sendMuted");
  return (
    <div className={styles.mixer}>
      <div className={styles.levels}>
        <Level label={t(outgoing ? "app.cloud.yourVoice" : "app.cloud.original")}
          icon={outgoing ? <MicIcon /> : <VolumeIcon />} max={1} step={0.01}
          value={original} disabled={mix.only} change={(value) => onMix({ original: value })} />
        <Level label={t("app.cloud.translated")} icon={<WaveIcon />} max={2} step={0.05}
          value={volume} change={onVolume} />
      </div>
      <div className={styles.footer}>
        <span className={styles.source} aria-live="polite">
          {outgoing ? t("app.cloud." + sent) : mix.sourceApp || t("app.cloud.all")}
        </span>
        <Switch checked={mix.only} label={t("app.cloud.only")} onChange={(only) => onMix({ only })} />
      </div>
      <div className={styles.options}>
        <Switch checked={mix.duck} disabled={mix.only || !original}
          label={t(outgoing ? "app.cloud.duckMic" : "app.cloud.duck")} onChange={(duck) => onMix({ duck })} />
        <Switch checked={mix.normalize} label={t("app.cloud.normalize")} onChange={(normalize) => onMix({ normalize })} />
      </div>
    </div>
  );
}
