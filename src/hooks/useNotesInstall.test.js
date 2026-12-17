import { describe, it, expect, vi } from "vitest";
import { api } from "@utils/api";
import { installNotes, installLabel, installError } from "./useNotesInstall";

describe("notes installer", () => {
  it("shares one download across views and releases it on failure and success", async () => {
    const download = vi.spyOn(api, "downloadModel")
      .mockRejectedValueOnce({ message: "notes_asr.checksum" })
      .mockResolvedValue(undefined);
    try {
      const first = installNotes();
      expect(installNotes()).toBe(first);
      await expect(first).rejects.toMatchObject({ message: "notes_asr.checksum" });
      await installNotes();
      await installNotes();
      expect(download).toHaveBeenCalledTimes(3);
      expect(download).toHaveBeenCalledWith("notes_asr", expect.any(Function));
    } finally {
      download.mockRestore();
    }
  });

  it("distinguishes download, installation and verification without leaking raw errors", () => {
    expect(installLabel("download", 12)).toContain("12%");
    expect(installLabel("runtime", 95)).not.toBe(installLabel("verify", 95));
    expect(installError({ kind: "download", message: "notes_asr.busy" })).not.toContain("notes_asr.");
    expect(installError(new Error("private path"))).not.toContain("private path");
  });
});
