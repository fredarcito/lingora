import { useRef, useState } from "react";
import { cx } from "@components/shared/cx";
import { PlusIcon, SearchIcon } from "@components/shared/icons";
import { useDismiss } from "@components/shared/Menu";
import styles from "./styles.module.css";

/** Lowercase and without accents, to match «reunion» with «Reunión». @param {string} s */
const fold = (s) => s.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

/**
 * A dashed «+ label» chip, next to other chips (`SourceChips`), that opens a
 * list to pick one item from, with a search box on top when the list is long.
 * Each option shows its `label` and, in gray on the right, its `hint` (a
 * date…). Enter picks the first match; Escape or a click outside closes it.
 * @param {{ label: string, options: { value: string, label: string, hint?: string }[], onPick: (value: string) => void,
 *   searchPlaceholder: string, emptyText: string, disabled?: boolean, className?: string }} props
 */
export default function PickerChip({ label, options, onPick, searchPlaceholder, emptyText, disabled = false, className }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const inputRef = useRef(/** @type {HTMLInputElement | null} */ (null));
  const close = () => {
    setOpen(false);
    setQuery("");
  };
  useDismiss(open, close);

  const words = fold(query).split(/\s+/).filter(Boolean);
  const shown = options.filter((o) => {
    const text = fold(`${o.label} ${o.hint ?? ""}`);
    return words.every((w) => text.includes(w));
  });
  const pick = (/** @type {string} */ value) => {
    onPick(value);
    close();
  };
  // Below this many options the search box is more in the way than a help.
  const searchable = options.length > 6;

  return (
    <span className={cx(styles.pickerChip, className)}>
      <button
        type="button"
        className={cx(styles.pickerChipButton, open && styles.isOpen)}
        disabled={disabled}
        aria-haspopup="listbox"
        aria-expanded={open}
        onClick={(e) => {
          e.stopPropagation();
          if (open) return close();
          setOpen(true);
          requestAnimationFrame(() => inputRef.current?.focus());
        }}
      >
        <PlusIcon />
        {label}
      </button>
      {open && (
        <div className={styles.pickerChipPanel} onClick={(e) => e.stopPropagation()}>
          {searchable && (
            <label className={styles.pickerChipSearch}>
              <SearchIcon />
              <input
                ref={inputRef}
                type="text"
                placeholder={searchPlaceholder}
                aria-label={searchPlaceholder}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && shown[0]) pick(shown[0].value);
                }}
              />
            </label>
          )}
          <div className={styles.pickerChipList} role="listbox" aria-label={label}>
            {shown.length === 0 && <p className={styles.pickerChipEmpty}>{emptyText}</p>}
            {shown.map((o) => (
              <button key={o.value} type="button" role="option" aria-selected={false} className={styles.pickerChipOption} onClick={() => pick(o.value)}>
                <span className={styles.pickerChipOptionLabel}>{o.label}</span>
                {o.hint && <span className={styles.pickerChipOptionHint}>{o.hint}</span>}
              </button>
            ))}
          </div>
        </div>
      )}
    </span>
  );
}
