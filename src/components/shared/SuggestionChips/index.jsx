import { cx } from "@components/shared/cx";
import { ArrowIcon, ChatIcon } from "@components/shared/icons";
import styles from "./styles.module.css";

/**
 * Ready-made questions for a chat: each one is a button that sends its own
 * text. As chips that wrap (`layout="chips"`, the default: a chat's empty
 * state and the follow-ups over the input) or as full-width rows
 * (`layout="list"`, for a narrow card such as Home's chat: long questions
 * stay left-aligned instead of wrapping inside a pill).
 * @param {{ options: { id: string, label: string }[], onPick: (label: string) => void, disabled?: boolean,
 *   layout?: "chips" | "list", className?: string }} props
 */
export default function SuggestionChips({ options, onPick, disabled = false, layout = "chips", className }) {
  const list = layout === "list";
  return (
    <div className={cx(styles.suggestionChips, list && styles.isList, className)}>
      {options.map((o) => (
        <button key={o.id} type="button" className={styles.suggestionChip} disabled={disabled} onClick={() => onPick(o.label)}>
          {list && (
            <span className={styles.suggestionIcon} aria-hidden="true">
              <ChatIcon />
            </span>
          )}
          <span className={styles.suggestionLabel}>{o.label}</span>
          {list && (
            <span className={styles.suggestionArrow} aria-hidden="true">
              <ArrowIcon />
            </span>
          )}
        </button>
      ))}
    </div>
  );
}
