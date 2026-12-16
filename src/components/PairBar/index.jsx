import { LISTEN, SPEAK, validTarget } from "@utils/liveCloud";
import { useT } from "@i18n";
import { SwapIcon, cx } from "@components/shared";
import styles from "./styles.module.css";

/**
 * The conversation languages, shared by both lanes. If the same language is picked
 * on both sides, they are swapped. They cannot be changed while a lane
 * is running: the sentence in progress would be left halfway between two languages.
 * In video mode it reads "English → Spanish": from what is heard to what is read.
 * With subtitles in the original (panel setting), the target is dimmed.
 * @param {{ pair: import("@app/types").LangPair, onChange: (pair: import("@app/types").LangPair) => void, locked: boolean, mode: import("@app/types").Mode, noTranslate: boolean }} props
 */
export default function PairBar({ lanes, pair, languages, onChange, locked, mode, noTranslate }) {
  const t = useT();
  /** @param {"you" | "them"} side @param {string} code */
  const pick = (side, code) => {
    const other = side === "you" ? "them" : "you";
    onChange(code === pair[other] ? { you: pair.them, them: pair.you } : { ...pair, [side]: code });
  };
  // Only local inputs require an installed listener. Each side is also
  // the target of the opposite lane when both directions are enabled.
  const engine = (direction) => lanes
    ? lanes.find((lane) => lane.direction === direction)
    : direction === LISTEN || mode === "call" ? { cloud: false } : null;
  const receives = (side) => engine(side === "you" ? LISTEN : SPEAK);
  const unavailable = (side, language) => {
    const source = engine(side === "them" ? LISTEN : SPEAK);
    return Boolean((source && !source.cloud && !language.can_listen) ||
      (receives(side)?.cloud && !validTarget(language.code)));
  };
  const allowed = (side, code) => {
    const language = languages.find((item) => item.code.toUpperCase() === code);
    return !language || !unavailable(side, language);
  };
  const canSwap = allowed("them", pair.you) && allowed("you", pair.them);
  const blocked = (side, language) => unavailable(side, language) ||
    (language.code.toUpperCase() === pair[side === "you" ? "them" : "you"] && !canSwap);
  /** @param {"you" | "them"} side @param {string} label @param {string} hint */
  const select = (side, label, hint) => (
    <label className={styles.pairSide} title={hint}>
      {label && <span>{label}</span>}
      <select value={pair[side]} onChange={(e) => pick(side, e.target.value)} disabled={locked} aria-label={hint}>
        {languages.map((l) => (
          <option key={l.code} value={l.code.toUpperCase()} disabled={blocked(side, l)}>
            {blocked(side, l)
              ? t("app.pair.soon", { name: l.name })
              : // No voice on this device: subtitles only toward that language.
                receives(side)?.cloud || l.female_voice || l.male_voice
                ? l.name
                : t("app.pair.noVoice", { name: l.name })}
          </option>
        ))}
      </select>
    </label>
  );
  const swap = (
    <button
      className={styles.pairSwap}
      onClick={() => onChange({ you: pair.them, them: pair.you })}
      disabled={locked || !canSwap}
      title={canSwap ? t("app.pair.swap") : t("app.pair.swapDisabled")}
    >
      <SwapIcon />
    </button>
  );
  return (
    <div
      className={cx(styles.pair, mode === "video" && noTranslate && styles.isUntranslated)}
      title={locked ? t("app.pair.locked") : undefined}
    >
      {mode === "video" ? (
        <>
          {select("them", "", t("app.pair.heard"))}
          {swap}
          {select("you", "", noTranslate ? t("app.pair.untranslated") : t("app.pair.translation"))}
        </>
      ) : (
        <>
          {select("you", t("app.pair.you"), t("app.pair.youSpeak"))}
          {swap}
          {select("them", t("app.pair.them"), t("app.pair.themSpeak"))}
        </>
      )}
    </div>
  );
}
