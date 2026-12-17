import { api } from "./api";
import { t } from "@i18n";

// Set at document creation by the native Apple Silicon build, never by
// browser sniffing. Other platforms keep their supported local recognizers.
export const MLX_NOTES = globalThis.__LINGORA_NOTES_MLX === true;

export function noteListener(lane) {
  return MLX_NOTES && Boolean(lane.notes);
}

export async function prepareListener(lane, lang) {
  if (!noteListener(lane)) return api.listenWarmUp(lang).catch(() => false);
  try {
    await api.notesAsrStart();
    return true;
  } catch (e) {
    if (e === "busy") throw new Error(t("diagnostics.notesInstall.busy"));
    throw new Error(t(e === "missing" ? "noteTaking.asrMissing" : "noteTaking.asrFailed"));
  }
}

export async function listenTo(lane, samples, lang) {
  if (!noteListener(lane)) return api.listen(samples, lang);
  try {
    return await api.notesAsrListen(samples);
  } catch {
    throw new Error(t("noteTaking.asrFailed"));
  }
}
