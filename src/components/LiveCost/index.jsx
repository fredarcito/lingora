import { useLang, useT } from "@i18n";
import { estimatedUsd, LISTEN, SPEAK } from "@utils/liveCloud";
import styles from "./styles.module.css";

/** A session estimate, including lanes that were stopped or hidden mid-call. */
export default function LiveCost({ usage, lanes, running }) {
  const { lang } = useLang();
  const t = useT();
  const amount = (value) => "US$ " + value.toLocaleString(lang, { minimumFractionDigits: 4, maximumFractionDigits: 4 });
  const directions = [LISTEN, SPEAK].filter((d) => usage[d] || lanes.some((l) => l.cloud && l.direction === d));
  const total = directions.reduce((sum, d) => sum + estimatedUsd(usage[d]), 0);
  return (
    <details className={styles.cost}>
      <summary>
        {t(!running && total ? "app.cloud.lastCost" : "app.cloud.cost")}
        <strong>{amount(total)}</strong>
      </summary>
      <div className={styles.breakdown}>
        {directions.map((d) => (
          <span key={d}>{t(`lanes.${d}.title`)} <strong>{amount(estimatedUsd(usage[d]))}</strong></span>
        ))}
      </div>
      <p>{t("app.cloud.costHint")}</p>
    </details>
  );
}
