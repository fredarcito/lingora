import { afterEach, expect, it, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { api } from "@utils/api";
import { SYSTEM_AUDIO } from "@utils/audio";
import { LISTEN, SPEAK, setConsent } from "@utils/liveCloud";
import { useCloudTranslation } from "./useCloudTranslation";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it("keeps one note through retries, isolates lanes and ignores late events after stop", async () => {
  vi.useFakeTimers();
  vi.stubGlobal("window", { setTimeout });
  const store = new Map();
  vi.stubGlobal("localStorage", { getItem: k => store.get(k), setItem: (k,v) => store.set(k,v) });
  for (const d of [LISTEN, SPEAK]) setConsent(d, true);
  const events = {};
  vi.spyOn(api, "liveStart").mockImplementation(async (options, receive) => { events[options.direction] = receive; });
  vi.spyOn(api, "liveStop").mockResolvedValue();
  const add = vi.fn();
  let cloud;
  function Harness() {
    cloud = useCloudTranslation({ inputs: [], recorderRef: { current: { add } }, local: { volumes: { [LISTEN]: 1, [SPEAK]: 1 } } });
    return null;
  }
  renderToStaticMarkup(<Harness />);
  const listen = { cloud: true, direction: LISTEN, inputDeviceId: SYSTEM_AUDIO, targetLang: "ES" };
  const speak = { cloud: true, direction: SPEAK, targetLang: "EN" };
  await cloud.startMany([listen, speak]);
  for (const d of [LISTEN, SPEAK]) events[d]({ type: "ready" });
  events[LISTEN]({ type: "text", source: "hello", translation: "hola" });
  events[SPEAK]({ type: "text", source: "buenos" });
  for (const attempt of [1, 2]) events[LISTEN]({ type: "reconnecting", attempt, limit: 6 });
  expect(add).toHaveBeenCalledTimes(1);
  events[SPEAK]({ type: "text", source: " días", translation: "good morning", done: true });
  events[LISTEN]({ type: "ready", recovered: true });
  events[LISTEN]({ type: "text", source: "thanks", translation: "gracias" });
  vi.advanceTimersByTime(5000);
  expect(add.mock.calls.map(([entry]) => entry.translation)).toEqual(["hola", "good morning", "gracias"]);
  events[LISTEN]({ type: "reconnecting", attempt: 1, limit: 6 });
  await cloud.stop(listen);
  events[LISTEN]({ type: "end" });
  events[LISTEN]({ type: "text", source: "obsolete", done: true });
  expect(add).toHaveBeenCalledTimes(3);
  expect(api.liveStart).toHaveBeenCalledTimes(2);
  expect(api.liveStop).toHaveBeenCalledExactlyOnceWith(LISTEN);
});
