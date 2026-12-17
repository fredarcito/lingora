import { SYSTEM_AUDIO } from "./audio";
import { VIRTUAL_MIC, apiLang } from "./lanes";

/** Mac only (the backend refuses elsewhere); `VITE_LIVE_GEMINI=false` at build time hides it. */
export const LIVE_ENABLED = /Mac/i.test(navigator.platform) && import.meta.env.VITE_LIVE_GEMINI !== "false";
export const LISTEN = "remote_to_local";
export const SPEAK = "local_to_remote";

const ENGINES_KEY = "lingora.liveEngines";
const engineChoices = (value) => ({ [LISTEN]: value?.[LISTEN] === true, [SPEAK]: value?.[SPEAK] === true });

export function loadEngines(enabled = LIVE_ENABLED) {
  if (!enabled) return {};
  try { return engineChoices(JSON.parse(localStorage.getItem(ENGINES_KEY))); }
  catch { return {}; }
}

export function storeEngines(value) {
  try { localStorage.setItem(ENGINES_KEY, JSON.stringify(engineChoices(value))); }
  catch { /* The selection still works for the current run. */ }
}

// Google Gemini 4 Live Translate, standard paid audio, 2026-12-17.
// https://aistudio.google.com/docs/pricing#gemini-4-live-translate
// Count the wire PCM at its native rates. Round only after summing lanes.
export function estimatedUsd({ input = 0, output = 0 } = {}) {
  return ((input / 16000) * 3.50 + (output / 24000) * 21) * 25 / 1_000_000;
}

export function addUsage(usage, direction, event) {
  const prev = usage[direction] ?? { input: 0, output: 0 };
  return { ...usage, [direction]: { input: prev.input + event.input, output: prev.output + event.output } };
}

/** Both main Play buttons share the visible lanes. Stop remains per lane. */
export function toggleTranslation(lane, visible, state, cloud) {
  const active = (l) => state[l.direction].running || state[l.direction].starting;
  if (active(lane)) return cloud.stop(lane);
  if (cloud.request || !visible.includes(lane)) return;
  return cloud.startMany(visible.filter((l) => !active(l)));
}

/** Call scope never starts a microphone by itself. */
export const inScope = (scope, direction) => scope === "both" || scope === direction;
export const validTarget = (code) => !["bo", "yue"].includes(apiLang(code));
export const consentKey = (direction) => "lingora.liveConsent.gemini." + direction;
// Consent given for a fixed voice did not include replicating the speaker.
const VOICE_CONSENT = "voice-replication";
const permission = (direction, app) => direction === LISTEN && app ? VOICE_CONSENT + ":" + app : VOICE_CONSENT;
export function consented(direction, app = "") {
  try { return localStorage.getItem(consentKey(direction)) === permission(direction, app); }
  catch { return false; }
}

export function setConsent(direction, on, app = "") {
  try {
    if (on) localStorage.setItem(consentKey(direction), permission(direction, app));
    else localStorage.removeItem(consentKey(direction));
  } catch { /* Ask again if preferences are unavailable. */ }
}

export const MIC_MODES = ["standard", "echo", "natural"];
const MIC_KEY = "lingora.gemini.micMode";

export function loadMicMode() {
  try {
    const mode = localStorage.getItem(MIC_KEY);
    if (MIC_MODES.includes(mode)) return mode;
  } catch { /* Use the default when preferences are unavailable. */ }
  return "standard";
}

export function storeMicMode(mode) {
  try { localStorage.setItem(MIC_KEY, mode); }
  catch { /* Session only. */ }
}

const MIX_KEY = "lingora.liveMix";
export const DEFAULT_MIX = { original: 0.2, only: false, duck: true, normalize: true, sourceApp: "" };

const SPEAK_MIX_KEY = "lingora.liveSpeakMix";
export const DEFAULT_SPEAK_MIX = { original: 0.15, only: true, duck: true, normalize: true };

export function loadMix(direction = LISTEN) {
  const speak = direction === SPEAK;
  const defaults = speak ? DEFAULT_SPEAK_MIX : DEFAULT_MIX;
  try {
    const saved = JSON.parse(localStorage.getItem(speak ? SPEAK_MIX_KEY : MIX_KEY));
    const mix = { ...defaults };
    for (const key of Object.keys(mix)) {
      if (typeof saved?.[key] === typeof mix[key]) mix[key] = saved[key];
    }
    mix.original = Math.min(1, Math.max(0, mix.original));
    return mix;
  } catch { return defaults; }
}

export function storeMix(mix, direction = LISTEN) {
  try { localStorage.setItem(direction === SPEAK ? SPEAK_MIX_KEY : MIX_KEY, JSON.stringify(mix)); }
  catch { /* Keep the session mix in memory. */ }
}

export function monitorMix({ original, only, duck, normalize }) {
  return { original: only ? 0 : original, duck, normalize };
}

/** Resolve the exact input. Never replace a missing selection with another source. */
export function liveOptions(lane, inputs, volume, mix = DEFAULT_MIX, micMode = "standard", speakMix = DEFAULT_SPEAK_MIX) {
  const listen = lane.direction === LISTEN;
  const target = apiLang(lane.targetLang);
  if (!validTarget(target)) throw new Error("language");
  if (listen && lane.inputDeviceId !== SYSTEM_AUDIO) throw new Error("system");
  const input = listen ? SYSTEM_AUDIO : lane.inputDeviceId
    ? inputs.find((d) => d.webId === lane.inputDeviceId)?.name : "";
  if (input == null || input === VIRTUAL_MIC) throw new Error("input");
  return { direction: lane.direction, target, input, output: lane.outputDevice, speak: lane.speak, volume,
    micMode: listen ? "standard" : micMode,
    sourceApp: listen ? mix.sourceApp : "", mix: lane.speak ? monitorMix(listen ? mix : speakMix) : null };
}

/** Live transcripts usually arrive as deltas. Accept cumulative updates too. */
function append(text, part) {
  if (!part) return text;
  if (text && part.startsWith(text) && part.length > text.length) return part;
  return text + part;
}

/** Input and output can arrive independently. Finish once, including on stop. */
export function transcriptBuffer() {
  let source = "", translation = "", language = "auto";
  return {
    push(event) {
      source = append(source, event.source);
      translation = append(translation, event.translation);
      if (event.language) language = event.language;
      return { source, translation, language };
    },
    take() {
      const entry = { transcript: source.trim(), translation: translation.trim(), source_lang: language };
      source = translation = "";
      language = "auto";
      return entry.transcript || entry.translation ? entry : null;
    },
  };
}
