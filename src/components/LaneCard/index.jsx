import { useCallback, useEffect, useState } from "react";
import { api, errorMessage } from "@utils/api";
import { SYSTEM_AUDIO } from "@utils/audio";
import { NO_SIGNAL_SECS, VIRTUAL_MIC, apiLang, originalText } from "@utils/lanes";
import { SPEED_MAX, SPEED_MIN, SPEED_MODES, SPEED_STEP, speedMode, speedRange, trimSilence } from "@utils/voice";
import { useStickToBottom } from "@hooks/useStickToBottom";
import { useArrivalTimes } from "@hooks/useArrivalTimes";
import { useObjectUrl } from "@hooks/useObjectUrl";
import { useAudioRoute } from "@hooks/useAudioRoute";
import { useLightDevice } from "@hooks/useLightDevice";
import { echoPossible } from "@utils/route";
import { t, useT } from "@i18n";
import LiveSettings from "@components/LiveSettings";
import LiveMixer from "@components/LiveMixer";
import { LIVE_ENABLED, LISTEN } from "@utils/liveCloud";
import Captions from "@components/Captions";
import LiveStatus from "@components/LiveStatus";
import PeoplePanel from "@components/PeoplePanel";
import VirtualMicNotice from "@components/VirtualMicNotice";
import VoiceOffer from "@components/VoiceOffer";
import MoreVoices from "@components/MoreVoices";
import VoiceStruggleNotice from "@components/VoiceStruggleNotice";
import { VOICES_CHANGED } from "@utils/voiceDownloads";
import {
  ArrowIcon,
  Dialog,
  FloatIcon,
  IconButton,
  LinkButton,
  PlayIcon,
  Segmented,
  SlidersIcon,
  Spinner,
  StopIcon,
  Switch,
  VolumeIcon,
  cx,
} from "@components/shared";
import styles from "./styles.module.css";

/** The lane direction's class: its color. */
const LANE_CLASS = { local_to_remote: styles.laneLocalToRemote };

/** Height of each level bar (share of the full height): uneven, like a sound wave. */
const BAR_SHAPE = [0.4, 0.8, 0.55, 0.95, 0.45, 0.7];

/** Sample sentence to test a voice, in its language. For the others, the Spanish one is translated. */
const VOICE_SAMPLES = {
  es: "Hola, así sonará la traducción con esta voz.",
  en: "Hi, this is how the translation will sound with this voice.",
  fr: "Bonjour, voici comment la traduction sonnera avec cette voix.",
  it: "Ciao, ecco come suonerà la traduzione con questa voce.",
  pt: "Olá, é assim que a tradução vai soar com esta voz.",
};

/**
 * The voices of each language already asked for in this session: reopening the
 * card shows them at once, without the controls moving when they arrive.
 * @type {Map<string, import("@utils/api").VoiceInfo[]>}
 */
const voiceCache = new Map();

/**
 * Lane card: header, main control, settings (in a dialog) and the
 * translations as subtitles (the most recent one at the bottom, highlighted).
 */
export default function LaneCard({ lane, micMode, onMicMode, mix, onMix, onEngine, compact, original, onOriginal, state: s, meter, volume, inputs, startBoth, onToggle, onChange, onVolume, saveNotes, onSaveNotes, floating, onFloating, onOpenSettings, multiVoice }) {
  const t = useT();
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [mixerOpen, setMixerOpen] = useState(false);
  const closeSettings = useCallback(() => {
    setSettingsOpen(false);
    setMixerOpen(false);
  }, []);
  const [detailsId, setDetailsId] = useState(null);
  const [showHistory, setShowHistory] = useState(false);
  /** @type {[import("@utils/api").VoiceInfo[], Function]} */
  const [voiceList, setVoiceList] = useState([]);
  const target = apiLang(lane.targetLang);

  // The voices of the language; they are checked again when returning to the app in case one was downloaded.
  useEffect(() => {
    if (!settingsOpen || lane.cloud) return;
    const load = () =>
      api
        .voices(target)
        .then((/** @type {import("@utils/api").VoiceInfo[]} */ list) => {
          voiceCache.set(target, list);
          setVoiceList(list);
        })
        .catch(() => setVoiceList([]));
    load();
    window.addEventListener("focus", load);
    window.addEventListener(VOICES_CHANGED, load);
    return () => {
      window.removeEventListener("focus", load);
      window.removeEventListener(VOICES_CHANGED, load);
    };
  }, [settingsOpen, target, lane.cloud]);
  // The speakers add-on may have been downloaded meanwhile (Diagnostics).
  const refreshMulti = multiVoice?.refresh;
  useEffect(() => {
    if (settingsOpen && !lane.cloud) refreshMulti?.();
  }, [settingsOpen, refreshMulti, lane.cloud]);
  const latestId = s.history[0]?.id;
  // Older entries no longer keep their audio (`addToHistory`): Details shows only the times.
  const detailsAudio = useObjectUrl(s.history.find((h) => h.id === detailsId)?.source_wav, "audio/wav");
  const live = [...s.heard.map((h) => h.text), s.partial].filter(Boolean).join(" ");

  // Follows the latest translation and what is being heard, unless the user scrolled up to reread.
  const feed = useStickToBottom([latestId, showHistory]);
  const arrived = useArrivalTimes(s.history);
  const { toBottom } = feed;
  // When the history opens, it starts at the latest.
  useEffect(() => {
    if (showHistory) toBottom("instant");
  }, [showHistory, toBottom]);

  const playLabel = startBoth ? t("app.lane.startBoth") : t("app.lane.start");
  const status = s.reconnecting ? t("app.cloud.reconnecting", s.reconnecting)
    : s.recovered ? t("app.cloud.recovered")
    : s.starting
    ? t("app.lane.status.preparing")
    : !s.running
      ? t("app.lane.status.paused")
      : meter?.speaking
        ? t("app.lane.status.detecting")
        : t("app.lane.status.listening");
  const noSignal = !s.reconnecting && s.running && meter && meter.silentSecs > NO_SIGNAL_SECS;
  // Square root: the voice through BlackHole comes in at a low level.
  const level = s.running && meter ? Math.min(1, Math.sqrt(meter.level) * 3) : 0;
  const barsMode = s.reconnecting || !s.running || noSignal ? null : meter?.speaking ? "isSpeaking" : "isListening";
  const entries = [...s.history].reverse();
  const same = !lane.cloud && lane.sourceLang === lane.targetLang;
  const speaks = lane.speak && !same;
  const mixing = speaks && lane.cloud;
  // If the chosen gender has no voice in this language, Rust uses the other one.
  const voice =
    lane.voice === "multi" && multiVoice ? "multi" : lane.voices[lane.voice] ? lane.voice : lane.voices.female ? "female" : "male";
  const voiceId = voiceList.some((v) => v.id === lane.voiceIds[target]) ? lane.voiceIds[target] : "";
  // Several voices needs Lingora's voices in the language and the speakers add-on.
  const hasLingoraVoices = voiceList.some((v) => v.engine === "supertonic");
  // "Your voice" is a choice of its own, next to the genders: Speak only, once
  // recorded and in a language it speaks (it is in the list then).
  const hasOwnVoice = lane.direction === "local_to_remote" && voiceList.some((v) => v.engine === "own");
  const ownChosen = hasOwnVoice && lane.voiceIds[target] === "own";
  const multiOk = hasLingoraVoices && multiVoice?.available === true;
  const showSource = !same && !lane.captionsOriginal && (lane.showSource ?? speaks);
  // A single setting for which text is shown: the translation, the original without
  // translating (only in Translate audio) or both.
  const subtitles = same || lane.captionsOriginal ? "original" : showSource ? "both" : "translated";
  const subtitleOptions = [
    ["translated", t("app.lane.subtitles.translated"), t("app.lane.subtitles.translated.hint")],
    ...(original !== undefined ? [["original", t("app.lane.subtitles.original"), t("app.lane.subtitles.original.hint")]] : []),
    ["both", t("app.lane.subtitles.both"), t("app.lane.subtitles.both.hint")],
  ];
  const tapsMac = lane.inputDeviceId === SYSTEM_AUDIO;
  // Speak with speakers: the microphone hears the call and Lingora's voice,
  // and translates them back to the other person. Unknown route: no warning.
  const watchesRoute = lane.direction === "local_to_remote" && speaks && !compact;
  const route = useAudioRoute(watchesRoute);
  const echoLoop = watchesRoute && route !== null && echoPossible(route);
  const inputName = tapsMac
    ? t("app.lane.input.mac")
    : (inputs.find((d) => d.webId && d.webId === lane.inputDeviceId)?.name ?? t("app.lane.input.default"));
  /** @param {string} value */
  const chooseSubtitles = (value) => {
    if (original !== undefined) onOriginal(value === "original");
    if (value !== "original") onChange({ showSource: value === "both" });
  };

  const subtitleRow = settingsOpen && (
    <div className={styles.settingRow}>
      <span className={styles.settingLabel}>{t("app.lane.subtitles")}</span>
      <Segmented
        value={subtitles}
        onChange={chooseSubtitles}
        options={subtitleOptions.map(([value, label, hint]) => ({ value, label, hint }))}
      />
    </div>
  );
  const devicesRow = settingsOpen && (
    <div className={styles.settingRow}>
      <span className={styles.settingLabel}>{t("app.lane.audio")}</span>
      <button
        className={styles.settingSummary}
        onClick={() => {
          closeSettings();
          onOpenSettings();
        }}
      >
        <span className={styles.settingSummaryText}>
          {inputName}
          {speaks && ` → ${lane.outputDevice || t("app.lane.output.default")}`}
        </span>
        <span className={styles.settingMore}>{t("app.lane.audio.change")}</span>
      </button>
    </div>
  );
  const mixer = mixing && (
    <LiveMixer outgoing={lane.direction !== LISTEN} mix={mix} onMix={onMix} volume={volume} onVolume={onVolume} />
  );

  return (
    <section className={cx(styles.lane, LANE_CLASS[lane.direction], s.running && styles.isRunning, compact && styles.isCompact)}>
      <header className={styles.laneHead}>
        <div>
          <div className={styles.langs}>
            <span>{lane.cloud ? t("app.cloud.auto") : lane.sourceLang}</span>
            {same ? (
              <span className={styles.langsNote}>{t("app.lane.sameLang")}</span>
            ) : (
              <>
                <ArrowIcon />
                <span>{lane.targetLang}</span>
              </>
            )}
          </div>
          <h2>{lane.title}{lane.cloud && t("app.cloud.badge")}</h2>
          <p className="muted">{lane.subtitle}</p>
        </div>
        <div className={styles.laneHeadActions}>
          {floating !== undefined && (
            <IconButton
              active={floating}
              onClick={onFloating}
              title={floating ? t("app.lane.floatClose") : t("app.lane.floatOpen")}
              aria-pressed={floating}
            >
              <FloatIcon />
            </IconButton>
          )}
          <IconButton
            active={settingsOpen}
            onClick={() => setSettingsOpen((v) => !v)}
            title={t("app.lane.settings")}
            aria-haspopup="dialog"
          >
            <SlidersIcon />
          </IconButton>
        </div>
      </header>

      {settingsOpen && (
        <Dialog
          light
          title={`${lane.title} · ${t("app.lane.settings")}`}
          closeLabel={t("app.lane.settings.close")}
          onClose={closeSettings}
        >
          <div className={cx(styles.settings, LANE_CLASS[lane.direction])}>
            {LIVE_ENABLED && (
              <LiveSettings lane={lane} busy={s.running || s.starting} onEngine={onEngine} onChange={onChange}
                micMode={micMode} onMicMode={onMicMode} mix={mix} onMix={onMix}
                mixer={mixer} devices={devicesRow} subtitles={subtitleRow} />
            )}
            {/* The essentials: what you see and what you hear. */}
            {!lane.cloud && subtitleRow}
            {/* In "Original" it stays, so the voice can be turned back on without leaving it. */}
            {!lane.cloud && (!same || original === true) && (
              <div className={styles.settingRow}>
                <span className={styles.settingLabel}>{t("app.lane.voice")}</span>
                <Segmented
                  value={!speaks ? "off" : ownChosen ? "own" : voice}
                  onChange={(value) => {
                    if (value === "off") return onChange({ speak: false });
                    if (value === "own") return onChange({ speak: true, voiceIds: { ...lane.voiceIds, [target]: "own" } });
                    // A specific voice of another gender no longer applies: it goes back to automatic.
                    // With several voices it stays: it is Person 1's voice. Leaving your voice, too.
                    const chosen = voiceList.find((v) => v.id === voiceId);
                    const { [target]: _, ...rest } = lane.voiceIds;
                    const drop = ownChosen || (value !== "multi" && chosen && chosen.gender !== value);
                    onChange({ speak: true, voice: value, ...(drop ? { voiceIds: rest } : {}) });
                  }}
                  options={[
                    {
                      value: "off",
                      label: t("app.lane.voice.off"),
                      // In Speak the voice is what the call hears: without it, nobody hears you.
                      hint: t(lane.direction === "local_to_remote" ? "app.lane.voice.off.hint.speak" : "app.lane.voice.off.hint"),
                    },
                    // It is read in every sentence: it can be changed while the lane is running.
                    {
                      value: "female",
                      label: t("app.lane.voice.female"),
                      disabled: !lane.voices.female,
                      hint: lane.voices.female ? undefined : t("app.lane.voice.female.missing"),
                    },
                    {
                      value: "male",
                      label: t("app.lane.voice.male"),
                      disabled: !lane.voices.male,
                      hint: lane.voices.male ? undefined : t("app.lane.voice.male.missing"),
                    },
                    ...(hasOwnVoice ? [{ value: "own", label: t("app.lane.voice.own"), hint: t("app.lane.voice.own.hint") }] : []),
                    ...(multiVoice
                      ? [
                          {
                            value: "multi",
                            label: t("app.lane.voice.multi"),
                            disabled: !multiOk,
                            hint: !hasLingoraVoices
                              ? t("app.lane.voice.multi.noVoices")
                              : multiOk
                                ? t("app.lane.voice.multi.hint")
                                : t("app.lane.voice.multi.missing"),
                          },
                        ]
                      : []),
                  ]}
                />
              </div>
            )}
            {/* The specific voice and the speed, at hand; the devices, in Settings. */}
            {!lane.cloud && speaks && (
              <VoiceControls
                lane={lane}
                volume={volume}
                onChange={onChange}
                multiVoice={voice === "multi" ? multiVoice : undefined}
                onOpenSettings={() => {
                  closeSettings();
                  onOpenSettings();
                }}
              />
            )}
            {/* No voice yet: one button downloads the one this computer should use. */}
            {!lane.cloud && !same && !lane.voices.female && !lane.voices.male && (
              <VoiceOffer lang={target} gender={lane.voice === "male" ? "male" : "female"} />
            )}

            {/* Devices: the app chooses them by itself; they are changed in Settings. */}
            {!lane.cloud && devicesRow}
          </div>
        </Dialog>
      )}

      <div className={styles.control}>
        <button
          className={cx(styles.toggle, s.running && styles.isRunning)}
          onClick={onToggle}
          disabled={s.starting && !lane.cloud}
          title={s.running || s.starting ? t("app.lane.stop") : playLabel}
        >
          {s.starting && lane.cloud ? <StopIcon /> : s.starting ? <Spinner /> : s.running ? <StopIcon /> : <PlayIcon />}
        </button>
        <div className={styles.controlStatus}>
          <span className={styles.statusText} aria-live={lane.cloud ? "polite" : undefined}>{status}</span>
          <span className={styles.statusSub}>
            {s.reconnecting ? t("app.cloud.gap") : s.recovered ? t("app.cloud.resumed") : s.pending > 0 ? t("app.lane.queued", { count: s.pending }) : s.running ? t("app.lane.autoTranslating") : startBoth ? playLabel : t("app.lane.pressToStart")}
          </span>
        </div>
        {saveNotes !== undefined && (
          <Switch
            className={styles.laneSave}
            title={saveNotes ? t("app.lane.saveNotes.on") : t("app.lane.saveNotes.off")}
            checked={saveNotes}
            onChange={onSaveNotes}
            label={t("app.lane.saveNotes")}
          />
        )}
        {/* The wave shape is always visible; the real level only stretches it, and the
            pulse inside says "someone is speaking" or, softer, "listening". Still when
            paused or without signal. */}
        <div className={cx(styles.bars, barsMode && styles[barsMode])} aria-hidden>
          {BAR_SHAPE.map((f, i) => (
            <span key={i} style={{ height: `${f * (s.running ? 0.6 + 0.4 * level : 0.5) * 100}%` }}>
              <i />
            </span>
          ))}
        </div>
        {mixing ? (
          <IconButton small label={lane.title + " · " + t("app.cloud.mixer")} aria-haspopup="dialog"
            onClick={() => setMixerOpen(true)}>
            <VolumeIcon />
          </IconButton>
        ) : speaks ? (
        <label className={styles.volume} title={t("app.lane.volume")}>
          <VolumeIcon />
          <input
            type="range"
            min="0"
            max="2"
            step="0.05"
            value={volume}
            onChange={(e) => onVolume(Number(e.target.value))}
            style={{ "--fill": `${(volume / 2) * 100}%` }}
          />
          <span className={styles.volumeValue}>{Math.round(volume * 100)}%</span>
        </label>
        ) : (
          <span className={styles.subtitlesOnly} title={t("app.lane.captionsOnly.hint")}>
            {t("app.lane.captionsOnly")}
          </span>
        )}
      </div>

      {mixerOpen && mixing && (
        <Dialog light title={lane.title + " · " + t("app.cloud.mixer")}
          closeLabel={t("app.lane.settings.close")} onClose={closeSettings}>
          <div className={cx(styles.settings, LANE_CLASS[lane.direction])}>{mixer}</div>
        </Dialog>
      )}

      {lane.direction === "local_to_remote" && speaks && !compact && (
        <VirtualMicNotice
          className={cx(styles.notice, styles.noticeWarn)}
          outputDevice={lane.outputDevice}
          running={s.running}
          onUse={() => onChange({ outputDevice: VIRTUAL_MIC })}
        />
      )}
      {/* Speak without a voice into the call's microphone: the call hears silence. */}
      {lane.direction === "local_to_remote" && !lane.speak && !same && lane.outputDevice === VIRTUAL_MIC && !compact && (
        <p className={cx(styles.notice, styles.noticeWarn)}>
          {t("app.lane.voiceOffInCall")} <LinkButton onClick={() => onChange({ speak: true })}>{t("app.lane.voiceOffInCall.turnOn")}</LinkButton>
        </p>
      )}
      {!lane.cloud && speaks && voice !== "multi" && !compact && (
        <VoiceStruggleNotice
          lang={target}
          gender={voice === "male" ? "male" : "female"}
          active={s.running}
          className={cx(styles.notice, styles.noticeWarn)}
          onUse={(id) => onChange({ voiceIds: { ...lane.voiceIds, [target]: id } })}
        />
      )}
      {lane.cloud && lane.direction !== LISTEN && micMode === "natural" && !echoLoop && (
        <p className={cx(styles.notice, styles.noticeWarn)}>{t("app.cloud.naturalWarning")}</p>
      )}
      {echoLoop && (
        <p className={cx(styles.notice, styles.noticeWarn)}>
          {route?.output_name ? t("app.lane.echo.named", { name: route.output_name }) : t("app.lane.echo")}
        </p>
      )}
      {noSignal && (
        <p className={cx(styles.notice, styles.noticeWarn)}>
          {lane.direction === "remote_to_local"
            ? tapsMac
              ? t("app.lane.noSignal.mac")
              : t("app.lane.noSignal.blackhole")
            : t("app.lane.noSignal.mic")}
        </p>
      )}
      {s.error && <p className={cx(styles.notice, styles.noticeError)}>{s.error}</p>}

      {!compact && !showHistory && (
        <Captions
          className={styles.captions}
          state={lane.captionsOriginal ? originalText(s) : s}
          live={live}
          showSource={showSource}
          onHistory={() => setShowHistory(true)}
        />
      )}
      {/* Outside the list: the list scrolls down by itself to the last sentence, and the button would stay hidden at the top. */}
      {!compact && showHistory && (
        <div className={styles.feedBar}>
          <span>{t("app.lane.history")}</span>
          <LinkButton onClick={() => setShowHistory(false)}>{t("app.lane.backToCaptions")}</LinkButton>
        </div>
      )}
      {!compact && showHistory && (
      <div className={styles.feedWrap}>
      <div className={styles.feed} ref={feed.ref} onScroll={feed.onScroll}>
        {entries.length === 0 ? (
          <div className={styles.empty}>
            <p>{t("app.lane.empty1")}</p>
            <p>{t("app.lane.empty2")}</p>
          </div>
        ) : (
          entries.map((h) => {
            const latest = h.id === latestId;
            return (
              <article key={h.id} className={cx(styles.line, latest && styles.isLatest)}>
                <div className={styles.lineBody}>
                  {/* To check what was said, the original always goes here (if it was translated). */}
                  {!same && h.transcript && <p className={styles.lineSource} dir="auto">{h.transcript}</p>}
                  <p className={styles.lineTarget} dir="auto">{h.translation}</p>
                </div>
                <div className={styles.lineAside}>
                  <time className={styles.lineTime}>{clock(arrived.get(h.id))}</time>
                  {/* Technical data: shown on hover; "voice skipped" is always visible. */}
                  {!lane.cloud && <button
                    className={cx(styles.lineMeta, (h.skipped || detailsId === h.id) && styles.isVisible)}
                    onClick={() => setDetailsId(detailsId === h.id ? null : h.id)}
                  >
                    {h.lagSecs === null
                      ? t("app.lane.soon")
                      : t(h.skipped ? "app.lane.lagSkipped" : "app.lane.lag", { secs: h.lagSecs.toFixed(1) })}
                  </button>}
                </div>
                {!lane.cloud && detailsId === h.id && (
                  <div className={styles.details}>
                    <p>
                      {t("app.lane.details", { dur: h.source_duration_secs.toFixed(1), stt: h.stt_ms, tr: h.translate_ms })}
                    </p>
                    {detailsAudio && <audio controls src={detailsAudio} preload="none" />}
                  </div>
                )}
              </article>
            );
          })
        )}
      </div>
      {feed.away && (
        <button className={styles.jump} onClick={() => toBottom()}>
          <ArrowIcon />
          {t("app.lane.jumpToLatest")}
        </button>
      )}
      </div>
      )}
      {/* The same foot as the subtitles: below the line, what is being heard. */}
      {!compact && showHistory && s.running && (
        <div className={styles.feedFoot}>
          <LiveStatus live={live} idle={s.heard.length ? t("captions.translating") : t("captions.listening")} />
        </div>
      )}
    </section>
  );
}

/** "12:04", in the system's format; empty without a time. @param {number | undefined} ms */
function clock(ms) {
  return ms ? new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) : "";
}

/** "Paulina · mujer, México · Premium" @param {import("@utils/api").VoiceInfo} v */
const voiceLabel = (v) =>
  [v.engine === "supertonic" ? t("app.voices.numbered", { n: v.name }) : v.name, [v.gender === "female" ? t("app.voices.gender.female") : v.gender === "male" ? t("app.voices.gender.male") : "", v.detail].filter(Boolean).join(", ")]
    .filter(Boolean)
    .join(" · ");

/**
 * The specific voice (with preview) and the maximum speed, on the lane's card:
 * they are changed often and must be at hand.
 * With several voices (`multiVoice`), one row per person instead of the specific voice.
 * Speak also points to "Your voice" while it is not recorded (it is recorded in Settings).
 * @param {{ lane: import("@app/types").Lane & { voices: { female: boolean, male: boolean } }, volume: number,
 *   onChange: (patch: Partial<import("@app/types").Lane>) => void, multiVoice?: import("@hooks/useMultiVoice").MultiVoice,
 *   onOpenSettings: () => void }} props
 */
function VoiceControls({ lane, volume, onChange, multiVoice, onOpenSettings }) {
  const t = useT();
  /** @type {[import("@utils/api").VoiceInfo[], Function]} */
  const target = apiLang(lane.targetLang);
  const [voiceList, setVoiceList] = useState(() => voiceCache.get(target) ?? []);
  /** The voice list for the language has arrived; until then the selector is disabled. */
  const [voicesLoaded, setVoicesLoaded] = useState(() => voiceCache.has(target));
  const [previewing, setPreviewing] = useState(false);
  const [previewError, setPreviewError] = useState("");
  const [moreOpen, setMoreOpen] = useState(false);
  const lightDevice = useLightDevice();
  // The languages "Your voice" speaks, to point Speak to it while it is not recorded.
  const [ownLangs, setOwnLangs] = useState(/** @type {string[]} */ ([]));
  useEffect(() => {
    if (lane.direction !== "local_to_remote") return;
    api
      .ownVoiceStatus()
      .then((status) => setOwnLangs(status.langs))
      .catch(() => {});
  }, [lane.direction]);

  // The voices of the language; they are checked again when returning to the app in case one was downloaded.
  useEffect(() => {
    const load = () =>
      api
        .voices(target)
        .then((/** @type {import("@utils/api").VoiceInfo[]} */ list) => {
          voiceCache.set(target, list);
          setVoiceList(list);
        })
        .catch(() => setVoiceList([]))
        .finally(() => setVoicesLoaded(true));
    load();
    window.addEventListener("focus", load);
    window.addEventListener(VOICES_CHANGED, load);
    return () => {
      window.removeEventListener("focus", load);
      window.removeEventListener(VOICES_CHANGED, load);
    };
  }, [target]);

  // If the chosen gender has no voice in this language, Rust uses the other one.
  const voice = lane.voices[lane.voice] ? lane.voice : lane.voices.female ? "female" : "male";
  const speed = speedRange(lane.maxSpeed);
  const voiceId = voiceList.some((v) => v.id === lane.voiceIds[target]) ? lane.voiceIds[target] : "";
  // Chosen next to the genders: no specific voice to pick, only its preview.
  const ownChosen = voiceId === "own";
  // Automatic uses the natural voice whenever the language has one, except on a
  // low-end computer with a light voice downloaded (`Pipeline::speak`).
  const lingoraVoices = voiceList.filter((v) => v.engine === "supertonic");
  const lightAuto = lightDevice && voiceList.some((v) => v.engine === "piper");
  const lingoraVoice =
    lingoraVoices.length > 0 && (Boolean(multiVoice) || voiceId.startsWith("supertonic:") || (!voiceId && !lightAuto));
  /** @param {string} id "" = automatic. */
  const chooseVoice = (id) => {
    const { [target]: _, ...rest } = lane.voiceIds;
    const chosen = voiceList.find((v) => v.id === id);
    onChange({ voiceIds: id ? { ...rest, [target]: id } : rest, ...(chosen?.gender ? { voice: chosen.gender } : {}) });
  };
  /**
   * Speaks a sample sentence with a voice (by default the chosen one), through the lane's output.
   * @param {string | null} [id] @param {"female" | "male"} [gender]
   */
  const previewVoice = async (id = voiceId || null, gender = voice) => {
    setPreviewing(true);
    setPreviewError("");
    try {
      const text =
        VOICE_SAMPLES[target] ?? (await api.translate(VOICE_SAMPLES.es, "es", target, "", () => {}, false, true)).translation;
      // At the lane's lowest speed: in Agile that is already faster than 1.
      const speech = await api.speak(text, target, gender, speedRange(lane.maxSpeed).base, id, lane.voiceHq);
      // The preview is for you: not into the call's microphone.
      const output = lane.outputDevice === VIRTUAL_MIC ? "" : lane.outputDevice;
      await api.playAudio(trimSilence(speech.audio, speech.sample_rate), speech.sample_rate, output, volume);
    } catch (e) {
      setPreviewError(errorMessage(e));
    } finally {
      setPreviewing(false);
    }
  };

  return (
    <>
      {multiVoice && (
        <div className={cx(styles.settingRow, styles.settingSub)}>
          <span className={styles.settingLabel} />
          <PeoplePanel
            multiVoice={multiVoice}
            voices={lingoraVoices}
            voiceLabel={voiceLabel}
            previewing={previewing}
            onPreview={(id, gender) => previewVoice(id, gender)}
          />
        </div>
      )}
      {/* Always in view, so the card does not jump when the voices arrive:
          disabled while they load or if the language has only one. */}
      {!multiVoice && ownChosen && (
        <div className={cx(styles.settingRow, styles.settingSub)}>
          <span className={styles.settingLabel} />
          <div>
            <button className={styles.voicePreview} onClick={() => previewVoice()} disabled={previewing} title={t("app.voices.preview.hint")}>
              {previewing ? <Spinner /> : t("app.voices.preview")}
            </button>
          </div>
        </div>
      )}
      {!multiVoice && !ownChosen && <div className={cx(styles.settingRow, styles.settingSub)}>
        <span className={styles.settingLabel} />
        <div className={styles.voicePick}>
          <select
            value={voiceId}
            onChange={(e) => chooseVoice(e.target.value)}
            disabled={!voicesLoaded || voiceList.length <= 1}
            aria-label={t("app.voices.specific")}
          >
            <option value="">{t(voice === "female" ? "app.voices.auto.female" : "app.voices.auto.male")}</option>
            {[
              ["supertonic", t("app.voices.group.supertonic")],
              ["piper", t("app.voices.group.light")],
              ["system", t("app.voices.group.system")],
            ].map(([engine, label]) => {
              const list = voiceList.filter((v) => v.engine === engine);
              return (
                list.length > 0 && (
                  <optgroup key={engine} label={label}>
                    {list.map((v) => (
                      <option key={v.id} value={v.id}>
                        {voiceLabel(v)}
                      </option>
                    ))}
                  </optgroup>
                )
              );
            })}
          </select>
          <button className={styles.voicePreview} onClick={() => previewVoice()} disabled={previewing} title={t("app.voices.preview.hint")}>
            {previewing ? <Spinner /> : t("app.voices.preview")}
          </button>
        </div>
      </div>}
      {!multiVoice && !ownChosen && (
        <div className={cx(styles.settingRow, styles.settingSub)}>
          <span className={styles.settingLabel} />
          <div className={styles.moreVoices}>
            <div className={styles.voiceLinks}>
              <LinkButton onClick={() => setMoreOpen((open) => !open)} aria-expanded={moreOpen}>
                {t(moreOpen ? "app.voices.more.hide" : "app.voices.more.show")}
              </LinkButton>
              {/* Speak, while "Your voice" is not recorded: it is recorded in Settings. */}
              {voicesLoaded && ownLangs.includes(target) && !voiceList.some((v) => v.engine === "own") && (
                <LinkButton onClick={onOpenSettings} title={t("app.voices.own.setup.hint")}>
                  {t("app.voices.own.setup")}
                </LinkButton>
              )}
            </div>
            {/* An accordion: always mounted, so its list is ready when it opens and
                it can fold back with the same animation. */}
            <div className={cx(styles.accordion, moreOpen && styles.isOpen)} inert={!moreOpen || undefined}>
              <div>
                <MoreVoices lang={target} gender={voice} onPick={chooseVoice} />
              </div>
            </div>
          </div>
        </div>
      )}
      {previewError && <p className="settings-note">{previewError}</p>}
      <div className={cx(styles.settingRow, styles.speedRow)}>
        <span className={styles.settingLabel}>{t("app.voices.speed")}</span>
        {/* The modes are shortcuts to stretches of the slider: picking one moves it
            to the mode's recommended value, moving it selects the mode it lands in. */}
        <div className={styles.speedControl}>
          <Segmented
            value={speedMode(lane.maxSpeed)}
            onChange={(id) => onChange({ maxSpeed: SPEED_MODES.find((m) => m.id === id)?.value ?? lane.maxSpeed })}
            options={SPEED_MODES.map((m) => ({ value: m.id, label: t(`app.voices.speed.mode.${m.id}`), hint: t(`app.voices.speed.mode.${m.id}.hint`) }))}
          />
          <label className={styles.speedPick} title={t("app.voices.speed.hint")}>
            <input
              type="range"
              className={styles.wide}
              min={SPEED_MIN}
              max={SPEED_MAX}
              step={SPEED_STEP}
              value={lane.maxSpeed}
              onChange={(e) => onChange({ maxSpeed: Number(e.target.value) })}
              style={{ "--fill": `${((lane.maxSpeed - SPEED_MIN) / (SPEED_MAX - SPEED_MIN)) * 100}%` }}
              aria-label={t("app.voices.speed.aria")}
            />
            <strong className={styles.fieldValue}>
              {speed.base > 1
                ? t("app.voices.speed.between", { base: speed.base.toFixed(2), max: speed.max.toFixed(2) })
                : t("app.voices.speed.upTo", { speed: speed.max.toFixed(2) })}
            </strong>
          </label>
        </div>
      </div>
      {/* Only Lingora's voices have the higher-quality mode; the system ones don't.
          Until the list arrives the row keeps its place, hidden, so nothing jumps. */}
      {(lingoraVoice || !voicesLoaded) && (
        <div className={cx(styles.settingRow, styles.settingSub, !voicesLoaded && styles.isPending)} aria-hidden={!voicesLoaded || undefined}>
          <span className={styles.settingLabel} />
          <Switch
            checked={lane.voiceHq ?? false}
            onChange={(on) => onChange({ voiceHq: on })}
            label={t("app.voices.hq")}
            title={t("app.voices.hq.hint")}
          />
        </div>
      )}
    </>
  );
}
