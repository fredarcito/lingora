import { useT } from "@i18n";
import { Button, Segmented, Switch } from "@components/shared";
import styles from "./styles.module.css";

/**
 * «Save to notes» above the lanes in a call: one note per session, written by both
 * lanes (Listen as the other people, Speak as "Me"), so it belongs to neither card.
 * With a single lane (Translate audio) the switch stays on its card.
 * Next to the switch, what happens with it on or off.
 * @param {{ scope: string, onScope: Function, onToggle: Function, running: boolean, locked: boolean, checked: boolean, onChange: (on: boolean) => void }} props
 */
export default function SaveNotesBar({ checked, onChange, scope, onScope, onToggle, running, locked }) {
  const t = useT();
  const hint = checked ? t("app.lane.saveNotes.on") : t("app.lane.saveNotes.off");
  return (
    <div className={styles.saveNotesBar}>
      <Segmented small check={false} value={scope} onChange={onScope} options={["remote_to_local", "both", "local_to_remote"].map((value) => ({
        value, label: t("app.scope." + value), disabled: locked,
      }))} />
      {scope === "both" && (
        <Button variant={running ? "stop" : "primary"} disabled={locked} onClick={onToggle}>
          {t(running ? "app.scope.stop" : "app.scope.start")}
        </Button>
      )}
      <Switch checked={checked} onChange={onChange} label={t("app.lane.saveNotes")} />
      <span className={styles.saveNotesHint} title={hint}>
        {hint}
      </span>
    </div>
  );
}
