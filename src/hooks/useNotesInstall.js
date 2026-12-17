import { useSyncExternalStore } from "react";
import { api, errorMessage } from "@utils/api";
import { t } from "@i18n";

// One operation shared by Welcome, Settings and Take notes. Navigating
// between them must not create a second install or lose its progress.
let task = null;
let state = { busy: false, stage: "", percent: 0, error: "", revision: 0 };
const listeners = new Set();
function subscribe(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
function publish(patch) {
  state = { ...state, ...patch };
  listeners.forEach((f) => f());
}
export const useNotesInstall = () => useSyncExternalStore(subscribe, () => state, () => state);

export function installError(e) {
  const code = errorMessage(e).split("notes_asr.")[1];
  if (code === "runtime") return t("diagnostics.notesInstall.runtimeError");
  return t("diagnostics.notesInstall." + (["busy", "checksum", "probe"].includes(code) ? code : "download"));
}

export function installNotes(onProgress = () => {}) {
  if (task) return task;
  publish({ busy: true, stage: "verify", percent: 0, error: "" });
  task = api.downloadModel("notes_asr", (p) => {
    publish({ stage: p.stage, percent: Math.min(99, Math.floor(100 * p.downloaded / (p.total || 1))) });
    onProgress(p);
  }).catch((e) => {
    publish({ error: installError(e) });
    throw e;
  }).finally(() => {
    task = null;
    publish({ busy: false, stage: "", revision: state.revision + 1 });
  });
  return task;
}

export function installLabel(stage, percent) {
  if (stage === "runtime" || stage === "verify") return t("diagnostics.notesInstall." + stage);
  return t("diagnostics.downloading") + " " + percent + "%";
}
