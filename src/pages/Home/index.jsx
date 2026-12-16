import { useMemo, useState } from "react";
import { useLang, useT } from "@i18n";
import { MenuButton } from "@components/Sidebar";
import PairBar from "@components/PairBar";
import ThemeToggle from "@components/ThemeToggle";
import { ActivityRow, Badge, CallIcon, ChatInput, LinkButton, ModeCard, PageHeader, PenIcon, SuggestionChips, SwapIcon, cx } from "@components/shared";
import { useNotesList } from "@hooks/useNotesList.js";
import { homeSuggestions, seededRandom } from "@utils/chat.js";
import { dateFormats, relativeDay } from "@utils/noteList.js";
import styles from "./styles.module.css";

/** How many notes the recent activity shows. */
const RECENT = 5;
/** Drawn once per launch: the chat suggestions rotate each time the app opens, not each time Home shows. */
const LAUNCH_SEED = Math.floor(Math.random() * 2 ** 32);

/**
 * The first screen: the three modes in one line each, the latest notes and
 * the chat with all the notes (a question typed there, or a suggestion
 * picked, opens the Chat page with it asked: `onChat`). Picking a mode
 * only calls `onPick`; the wiring (changing mode, going to Translate)
 * lives in `App`. With a lane
 * running (`running`) only the running mode (`mode`) can be picked: it goes
 * back to it, and its card is the one highlighted. Nothing runs: all cards look alike.
 * @param {{
 *   visible: boolean, mode: import("@app/types").Mode, running: boolean, callMode: boolean,
 *   pair: import("@app/types").LangPair, languages: import("@utils/api").LanguageInfo[],
 *   onPair: (pair: import("@app/types").LangPair) => void, noTranslate: boolean,
 *   onPick: (mode: import("@app/types").Mode) => void, onMenu: () => void,
 *   onOpenNote: (id: string) => void, onSeeAll: () => void, onChat: (question?: string) => void,
 * }} props
 */
export default function Home({ visible, mode, running, callMode, pair, languages, onPair, noTranslate, onPick, onMenu, onOpenNote, onSeeAll, onChat }) {
  const t = useT();
  const [question, setQuestion] = useState("");
  const startChat = () => {
    onChat(question);
    setQuestion("");
  };
  const { lang } = useLang();
  const formats = useMemo(() => dateFormats(lang), [lang]);
  const { notes, loaded } = useNotesList({ active: visible, live: null, formats, t });
  const recent = notes.slice(0, RECENT);
  const suggestions = useMemo(() => homeSuggestions(notes, new Date(), seededRandom(LAUNCH_SEED)).map(({ id, name }) => ({ id, label: t(`chat.all.suggest.${id}`, { name }) })), [notes, t]);

  /** @type {[import("@app/types").Mode, "audio" | "call" | "notes", string, import("react").ReactNode][]} */
  const modes = [
    ["video", "audio", "audio", <SwapIcon key="a" />],
    ["notes", "notes", "notes", <PenIcon key="n" />],
    ["call", "call", "call", <CallIcon key="c" />],
  ];

  return (
    <main className="app" hidden={!visible}>
      <header className="topbar">
        <div className="brand">
          <MenuButton onClick={onMenu} recording={running} />
          <PageHeader title={t("home.title")} subtitle={t("home.subtitle")} />
        </div>
        <div className={styles.origin}>
          <span>{t("home.origin")}</span>
          <PairBar pair={pair} languages={languages} onChange={onPair} locked={running} mode="video" noTranslate={noTranslate} />
          <ThemeToggle />
        </div>
      </header>
      <div className="notes-scroll">
        <div className={cx("notes-column", styles.column)}>
          <div className={styles.modes}>
            {modes.map(([value, key, tone, icon]) => {
              const locked = value === "call" && !callMode;
              const isRunning = running && mode === value;
              return (
                <ModeCard
                  key={value}
                  tone={tone}
                  icon={icon}
                  title={t(`home.${key}.title`)}
                  description={t(`home.${key}.desc`)}
                  action={locked ? t("app.mode.callSoon") : isRunning ? t("home.running.action") : t(`home.${key}.action`)}
                  highlighted={isRunning}
                  disabled={locked || (running && mode !== value)}
                  hint={locked ? t("app.mode.callSoon.hint") : running && mode !== value ? t("app.mode.stopToChange") : undefined}
                  onClick={() => onPick(value)}
                />
              );
            })}
          </div>
          <div className={styles.lower}>
            <section className={styles.panel} aria-labelledby="home-recent">
              <div className={styles.panelHead}>
                <h2 id="home-recent">{t("home.recent")}</h2>
                <LinkButton onClick={onSeeAll}>{t("home.seeAll")}</LinkButton>
              </div>
              {loaded && recent.length === 0 && <p className="muted">{t("home.recent.empty")}</p>}
              <ul className={styles.list}>
                {recent.map((n) => (
                  <li key={n.id}>
                    <ActivityRow
                      icon={n.kind === "notes" ? <PenIcon /> : <SwapIcon />}
                      tone={n.kind === "notes" ? "notes" : "audio"}
                      title={n.title}
                      subtitle={[n.summary_line || n.preview, relativeDay(n.created_at, formats, t)].filter(Boolean).join(" · ")}
                      action={t("home.open")}
                      onClick={() => onOpenNote(n.id)}
                    />
                  </li>
                ))}
              </ul>
            </section>
            <section className={cx(styles.panel, styles.chat)} aria-labelledby="home-chat">
              <div className={styles.panelHead}>
                <h2 id="home-chat">{t("home.chat.title")}</h2>
              </div>
              <p className="muted">{t("home.chat.desc")}</p>
              {suggestions.length > 0 && <SuggestionChips layout="list" options={suggestions} onPick={onChat} />}
              <ChatInput
                className={styles.chatComposer}
                value={question}
                onChange={setQuestion}
                onSend={startChat}
                onStop={() => {}}
                busy={false}
                placeholder={t("home.chat.placeholder")}
                sendLabel={t("home.chat.action")}
                stopLabel={t("home.chat.action")}
              />
            </section>
          </div>
        </div>
      </div>
    </main>
  );
}
