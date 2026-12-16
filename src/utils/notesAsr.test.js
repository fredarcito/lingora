import { afterEach, expect, it, vi } from "vitest";

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.resetModules();
});

async function setup(enabled = true) {
  vi.stubGlobal("__LINGORA_NOTES_MLX", enabled);
  const { api } = await import("./api");
  vi.spyOn(api, "listenWarmUp").mockResolvedValue(true);
  vi.spyOn(api, "listen").mockResolvedValue([]);
  vi.spyOn(api, "notesAsrStart").mockResolvedValue();
  vi.spyOn(api, "notesAsrListen").mockResolvedValue([{ text: "Pajarita.", start: 0, end: 0.7 }]);
  return { api, ...await import("./notesAsr") };
}

it("routes both meeting tracks to the notes worker and never switches models on failure", async () => {
  const { api, prepareListener, listenTo } = await setup();
  for (const direction of ["remote_to_local", "local_to_remote"]) {
    const lane = { notes: true, direction };
    await prepareListener(lane, "en");
    expect(await listenTo(lane, new Float32Array(16000), "en")).toHaveLength(1);
    api.notesAsrListen.mockRejectedValueOnce("closed");
    await expect(listenTo(lane, new Float32Array(16000), "en")).rejects.toThrow();
  }
  expect(api.listenWarmUp).not.toHaveBeenCalled();
  expect(api.listen).not.toHaveBeenCalled();
});

it.each([[true, false], [false, true]])("preserves local routing for MLX=%s notes=%s", async (enabled, notes) => {
  const { api, prepareListener, listenTo } = await setup(enabled);
  await prepareListener({ notes }, "es");
  await listenTo({ notes }, new Float32Array(10), "es");
  expect(api.listen).toHaveBeenCalledOnce();
  expect(api.notesAsrStart).not.toHaveBeenCalled();
});

it("delivers the final short utterance before stop resolves", async () => {
  const { api, listenTo } = await setup();
  const { startAutoCapture, SYSTEM_AUDIO } = await import("./audio");
  let feed;
  vi.spyOn(api, "systemAudioStart").mockImplementation(async cb => { feed = cb; return 16000; });
  vi.spyOn(api, "systemAudioStop").mockResolvedValue();
  const onSegment = vi.fn();
  const capture = await startAutoCapture(SYSTEM_AUDIO, {
    listenInterval: 1.2, listen: samples => listenTo({ notes: true }, samples, "en"),
    onSegment, onPartial: vi.fn(),
  });
  for (let i = 0; i < 8; i++) feed(new Float32Array(1600).fill(0.08));
  await capture.stop();
  expect(onSegment).toHaveBeenCalledWith(expect.any(Uint8Array), expect.objectContaining({
    complete: true, heard: "Pajarita.", final: true,
  }));
  expect(api.notesAsrListen).toHaveBeenCalledOnce();
});
