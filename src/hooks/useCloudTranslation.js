import { useEffect, useRef, useState } from "react";
import { t } from "@i18n";
import { api } from "@utils/api";
import { addToHistory, EMPTY_STATE } from "@utils/lanes";
import { useStoredPref } from "./useStoredPref";
import { addUsage, loadMicMode, storeMicMode, loadMix, storeMix, monitorMix, consented, liveOptions, setConsent, transcriptBuffer, LISTEN, SPEAK } from "@utils/liveCloud";

let sequence = 0;

/** Session ownership stays in Rust. A fresh channel per start isolates late events. */
export function useCloudTranslation({ inputs, recorderRef, local, mode, anyRunningRef }) {
  const [micMode, changeMicMode] = useStoredPref(loadMicMode, storeMicMode);
  const [mix, saveMix] = useStoredPref(loadMix, storeMix);
  const [speakMix, saveSpeakMix] = useStoredPref(() => loadMix(SPEAK), (next) => storeMix(next, SPEAK));
  const mixes = { [LISTEN]: mix, [SPEAK]: speakMix };
  const [state, setState] = useState({ [LISTEN]: EMPTY_STATE, [SPEAK]: EMPTY_STATE });
  const [usage, setUsage] = useState({});
  const [meters, setMeters] = useState({});
  const [request, setRequest] = useState(null);
  const sessions = useRef({});
  const patch = (d, change) => setState((prev) => ({ ...prev, [d]: { ...prev[d], ...change } }));

  useEffect(() => () => {
    for (const [d, session] of Object.entries(sessions.current)) {
      clearTimeout(session.timer);
      clearTimeout(session.notice);
      void api.liveStop(d).catch(() => {});
    }
    sessions.current = {};
  }, []);

  const open = (lane) => {
    const d = lane.direction;
    if (sessions.current[d]) return;
    let options;
    try { options = liveOptions(lane, inputs, local.volumes[d], mix, micMode, speakMix); }
    catch (e) { patch(d, { error: t("app.cloud." + e.message) }); return; }
    const session = { timer: 0, notice: 0, last: performance.now(), stopped: false, pending: null };
    sessions.current[d] = session;
    const buffer = transcriptBuffer();
    let id = ++sequence;
    const finish = () => {
      clearTimeout(session.timer);
      const pair = buffer.take();
      if (!pair) { patch(d, { draft: null, partial: "" }); return; }
      const entry = { ...pair, direction: d, target_lang: options.target, id, captionKey: id, lagSecs: null };
      id = ++sequence;
      setState((prev) => ({
        ...prev, [d]: { ...prev[d], draft: null, partial: "", history: addToHistory(prev[d].history, entry) },
      }));
      recorderRef.current?.add({
        direction: d, source_lang: pair.source_lang, target_lang: options.target,
        source: pair.transcript, translation: pair.translation || null,
      });
    };
    const receive = (event) => {
      if (sessions.current[d] !== session) return;
      if (event.type === "usage") {
        setUsage((prev) => addUsage(prev, d, event));
      } else if (event.type === "reconnecting") {
        if (session.stopped) return;
        // End the draft once, but keep the note and the lane alive during the gap.
        finish();
        clearTimeout(session.notice);
        setMeters((prev) => ({ ...prev, [d]: null }));
        patch(d, { reconnecting: { attempt: event.attempt, limit: event.limit }, recovered: false });
      } else if (event.type === "ready") {
        if (session.stopped) return;
        session.last = performance.now();
        patch(d, { starting: false, running: true, reconnecting: null, recovered: !!event.recovered });
        if (event.recovered) {
          session.notice = window.setTimeout(() => {
            if (sessions.current[d] === session) patch(d, { recovered: false });
          }, 4500);
        }
      } else if (event.type === "meter") {
        const now = performance.now();
        if (event.level > 0.0005) session.last = now;
        const meter = { level: event.level, speaking: event.level > 0.008, silentSecs: (now - session.last) / 1000 };
        setMeters((prev) => ({ ...prev, [d]: meter }));
      } else if (event.type === "text") {
        const { source, translation } = buffer.push(event);
        patch(d, { partial: source, draft: { key: id, text: translation, source } });
        clearTimeout(session.timer);
        if (event.done || translation.length > 500 || source.length > 800) finish();
        else session.timer = window.setTimeout(finish, /[.!?。！？]\s*$/.test(translation) ? 650 : 2000);
      } else if (event.type === "end") {
        finish();
        clearTimeout(session.notice);
        delete sessions.current[d];
        patch(d, { running: false, starting: false, reconnecting: null, recovered: false, error: !session.stopped && event.error ? t("app.cloud." + event.error) : null });
      }
    };
    patch(d, { starting: true, error: null, reconnecting: null, recovered: false });
    session.pending = api.liveStart({ ...options, consent: true }, receive).catch((error) =>
      receive({ type: "end", error: ["busy", "access"].includes(error) ? error : "disconnected" }));
  };

  const launch = async (lanes) => {
    // Reset once per session, including a new local-only run. A second
    // lane or a network reconnection belongs to the current session.
    if (!anyRunningRef?.current && !Object.keys(sessions.current).length) setUsage({ mode });
    await Promise.all(lanes.map((lane) => lane.cloud ? open(lane) : local.start(lane)));
  };
  const startMany = async (lanes) => {
    const missing = lanes.filter((lane) => lane.cloud && !consented(lane.direction, mix.sourceApp));
    if (missing.length) {
      setRequest({ lanes, missing });
      return;
    }
    await launch(lanes);
  };
  const approve = () => {
    request.missing.forEach(({ direction }) => setConsent(direction, true, mix.sourceApp));
    setRequest(null);
    void launch(request.lanes);
  };
  const stop = async (lane) => {
    if (!lane.cloud) return local.stop(lane);
    const d = lane.direction;
    const session = sessions.current[d];
    if (!session || session.stopped) return;
    session.stopped = true;
    try {
      await session.pending;
      if (sessions.current[d] === session) await api.liveStop(d);
    } catch {
      session.stopped = false;
      patch(d, { error: t("app.cloud.stopError") });
    }
  };
  const updateOutput = (d, value, settings) => {
    if (!sessions.current[d]) return;
    void api.liveVolume(d, value, monitorMix(settings))
      .catch(() => patch(d, { error: t("app.cloud.output") }));
  };
  const changeMix = (d, patchMix) => {
    const next = { ...mixes[d], ...patchMix };
    if (d === SPEAK) saveSpeakMix(next);
    else saveMix(next);
    updateOutput(d, local.volumes[d], next);
  };
  const changeVolume = (d, value) => {
    local.changeVolume(d, value);
    updateOutput(d, value, mixes[d]);
  };
  return { usage: usage.mode === mode ? usage : {}, micMode, changeMicMode, mix, mixes, changeMix, state, meters, request, approve, cancel: () => setRequest(null), startMany, start: (lane) => startMany([lane]), stop, changeVolume };
}
