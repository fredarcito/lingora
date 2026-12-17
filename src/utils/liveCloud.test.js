import { describe, expect, it, vi } from "vitest";
import { LANES, resolveLanes, VIRTUAL_MIC } from "./lanes";
import { SYSTEM_AUDIO } from "./audio";
import { toggleTranslation, loadEngines, storeEngines, storeMix, loadMicMode, storeMicMode, DEFAULT_MIX, loadMix, monitorMix, consented, inScope, LISTEN, liveOptions, setConsent, SPEAK, transcriptBuffer } from "./liveCloud";

const settings = {
  mode: "call", pair: { you: "ES", them: "EN" },
  langInfo: () => ({ female_voice: false, male_voice: false }),
};

describe("engine preferences", () => {
  it("remembers only explicit choices, independently of consent and build flags", () => {
    const values = new Map();
    vi.stubGlobal("localStorage", {
      getItem: (k) => values.get(k), setItem: (k, v) => values.set(k, v),
    });
    try {
      expect(loadEngines(true)[LISTEN]).toBeFalsy();
      storeEngines({ [LISTEN]: true, [SPEAK]: false, key: "never-save" });
      expect(loadEngines(true)).toEqual({ [LISTEN]: true, [SPEAK]: false });
      expect(loadEngines(false)).toEqual({});
      expect(consented(LISTEN)).toBe(false);
      expect([...values.values()].join("")).not.toContain("never-save");
      storeEngines({ [LISTEN]: false, [SPEAK]: true });
      expect(loadEngines(true)).toEqual({ [LISTEN]: false, [SPEAK]: true });
      values.set("lingora.liveEngines", '{"remote_to_local":"false"}');
      expect(loadEngines(true)[LISTEN]).toBe(false);
      values.set("lingora.liveEngines", "{");
      expect(loadEngines(true)).toEqual({});
    } finally { vi.unstubAllGlobals(); }
  });
});

describe("lane playback", () => {
  const listen = { direction: LISTEN, cloud: true };
  const speak = { direction: SPEAK, cloud: false };
  const both = [listen, speak];
  const idle = { [LISTEN]: {}, [SPEAK]: {} };
  it.each(both)("starts both lanes through the shared consent check from $direction", (lane) => {
    const cloud = { startMany: vi.fn() };
    toggleTranslation(lane, both, idle, cloud);
    expect(cloud.startMany).toHaveBeenCalledExactlyOnceWith(both);
  });
  it.each(both)("only starts the selected lane for $direction", (lane) => {
    const cloud = { startMany: vi.fn() };
    toggleTranslation(lane, [lane], idle, cloud);
    expect(cloud.startMany).toHaveBeenCalledExactlyOnceWith([lane]);
  });
  it.each(["running", "starting"])("does not restart a %s lane and keeps Stop independent", (flag) => {
    const cloud = { startMany: vi.fn(), stop: vi.fn() };
    const state = { ...idle, [SPEAK]: { [flag]: true } };
    toggleTranslation(listen, both, state, cloud);
    expect(cloud.startMany).toHaveBeenCalledExactlyOnceWith([listen]);
    toggleTranslation(speak, both, state, cloud);
    expect(cloud.stop).toHaveBeenCalledExactlyOnceWith(speak);
  });
  it("waits for the pending consent dialog", () => {
    const cloud = { startMany: vi.fn(), request: {} };
    toggleTranslation(listen, both, idle, cloud);
    expect(cloud.startMany).not.toHaveBeenCalled();
  });
});

describe("call directions", () => {
  it.each([[LISTEN, true, false], [SPEAK, false, true], ["both", true, true]])(
    "only enables the requested sources for %s", (scope, listen, speak) => {
      expect(inScope(scope, LISTEN)).toBe(listen);
      expect(inScope(scope, SPEAK)).toBe(speak);
    },
  );
  it("keeps local defaults, supports mixed engines and isolates Take notes", () => {
    const engines = { [SPEAK]: true };
    expect(resolveLanes(LANES, settings).every((lane) => !lane.cloud)).toBe(true);
    const [listen, speak] = resolveLanes(LANES, { ...settings, engines });
    expect(listen.cloud).toBe(false);
    expect(speak).toMatchObject({ cloud: true, outputDevice: VIRTUAL_MIC, speak: true, targetLang: "EN" });
    const notes = resolveLanes(LANES, { ...settings, engines, mode: "notes", meeting: true });
    expect(notes.every((lane) => !lane.cloud && !lane.speak)).toBe(true);
  });
  it("retains the cloud target when only original captions are displayed", () => {
    const [listen] = resolveLanes([{ ...LANES[0], speak: false }], {
      ...settings, engines: { [LISTEN]: true }, mode: "video", noTranslate: true,
    });
    expect(listen).toMatchObject({ cloud: true, targetLang: "ES", captionsOriginal: true });
  });
  it("keeps the selected source independent from playback and the outgoing mic", () => {
    const lane = { ...LANES[0], inputDeviceId: SYSTEM_AUDIO, speak: true };
    const mix = { ...DEFAULT_MIX, sourceApp: "browser" };
    expect(liveOptions(lane, [], 1, mix)).toMatchObject({ mix: { original: 0.2, normalize: true, duck: true }, sourceApp: "browser" });
    expect(liveOptions({ ...lane, speak: false }, [], 1, mix)).toMatchObject({ mix: null, sourceApp: "browser" });
    expect(liveOptions({ ...LANES[1], inputDeviceId: "" }, [], 1, mix)).toMatchObject({ mix: { original: 0 }, sourceApp: "" });
    expect(monitorMix({ ...mix, only: true }).original).toBe(0);
    expect(monitorMix(mix).original).toBe(0.2);
  });
  it("saves outgoing gain separately and restores it after translation-only mode", () => {
    const items = new Map();
    vi.stubGlobal("localStorage", { getItem: (k) => items.get(k), setItem: (k, v) => items.set(k, v) });
    try {
      const mic = { ...LANES[1], inputDeviceId: "" };
      expect(loadMix(SPEAK)).toMatchObject({ original: 0.15, only: true });
      storeMix({ ...loadMix(), original: 0.25, sourceApp: "browser" });
      storeMix({ ...loadMix(SPEAK), only: false }, SPEAK);
      const start = () => liveOptions(mic, [], 1.4, loadMix(), "natural", loadMix(SPEAK));
      expect(start()).toMatchObject({ mix: { original: 0.15, normalize: true, duck: true }, sourceApp: "", volume: 1.4 });
      storeMix({ ...loadMix(SPEAK), only: true }, SPEAK);
      expect(start().mix.original).toBe(0);
      expect(loadMix(SPEAK).original).toBe(0.15);
      expect(loadMix()).toMatchObject({ original: 0.25, sourceApp: "browser" });
    } finally { vi.unstubAllGlobals(); }
  });
  it("bounds saved gain and ignores invalid switches", () => {
    vi.stubGlobal("localStorage", { getItem: () => JSON.stringify({ original: 5, only: "false" }) });
    expect(loadMix()).toEqual({ ...DEFAULT_MIX, original: 1 });
    vi.unstubAllGlobals();
  });
  it("limits microphone processing preferences to Speak", () => {
    let saved = "unknown";
    vi.stubGlobal("localStorage", { getItem: () => saved, setItem: (_, value) => { saved = value; } });
    try {
      expect(loadMicMode()).toBe("standard");
      storeMicMode("natural");
      expect(loadMicMode()).toBe("natural");
      expect(liveOptions(LANES[1], [], 1, DEFAULT_MIX, loadMicMode()).micMode).toBe("natural");
      expect(liveOptions({ ...LANES[0], inputDeviceId: SYSTEM_AUDIO }, [], 1, DEFAULT_MIX, "natural").micMode).toBe("standard");
    } finally { vi.unstubAllGlobals(); }
  });
  it("never substitutes a different input", () => {
    expect(() => liveOptions(LANES[0], [], 1)).toThrow("system");
    const mic = { ...LANES[1], inputDeviceId: "id" };
    expect(() => liveOptions(mic, [], 1)).toThrow("input");
    expect(() => liveOptions(mic, [{ webId: "id", name: VIRTUAL_MIC }], 1)).toThrow("input");
    expect(liveOptions(mic, [{ webId: "id", name: "USB" }], 1).input).toBe("USB");
    expect(() => liveOptions({ ...mic, targetLang: "YUE" }, [], 1)).toThrow("language");
  });
  it("requires fresh consent for voice replication on each direction", () => {
    const values = new Map([["lingora.summaryConsent.gemini", "true"]]);
    values.set("lingora.liveConsent.gemini." + LISTEN, "true");
    vi.stubGlobal("localStorage", {
      getItem: (k) => values.get(k), setItem: (k, v) => values.set(k, v), removeItem: (k) => values.delete(k),
    });
    try {
      expect(consented(LISTEN)).toBe(false);
      setConsent(LISTEN, true);
      expect(consented(LISTEN)).toBe(true);
      expect(consented(SPEAK)).toBe(false);
      setConsent(LISTEN, true, "browser");
      expect(consented(LISTEN, "browser")).toBe(true);
      expect(consented(LISTEN, "other")).toBe(false);
      expect(consented(LISTEN)).toBe(false);
      setConsent(LISTEN, false);
      expect(consented(LISTEN)).toBe(false);
    } finally { vi.unstubAllGlobals(); }
  });
});

describe("streaming text", () => {
  it("handles separate events, cumulative text and a final flush only once", () => {
    const buffer = transcriptBuffer();
    buffer.push({ source: "Hello", language: "en" });
    buffer.push({ translation: "Hola" });
    buffer.push({ source: " world" });
    buffer.push({ translation: "Hola mundo" });
    expect(buffer.take()).toEqual({ transcript: "Hello world", translation: "Hola mundo", source_lang: "en" });
    expect(buffer.take()).toBeNull();
    buffer.push({ source: "Buen día" });
    expect(buffer.take()).toEqual({ transcript: "Buen día", translation: "", source_lang: "auto" });
  });
});
