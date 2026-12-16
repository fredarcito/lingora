import { describe, expect, it } from "vitest";
import {
  MAX_HISTORY,
  TITLE_CHARS,
  chatGroups,
  chatTitle,
  HOME_POOLS,
  homeSuggestions,
  seededRandom,
  isCheckedCitation,
  lastAnswerNotes,
  localDate,
  messageTime,
  newChatId,
  newMessage,
  requestTurns,
  sourceChips,
  splitCitations,
  splitTimes,
  streamingCitesView,
  trailingCitations,
  streamingView,
  trailingTimes,
  unaskedSuggestions,
} from "./chat";

const m = (role, text) => ({ role, text, at: "2026-11-13T10:00:00.000Z" });

describe("newMessage", () => {
  it("stamps the time", () => {
    expect(newMessage("user", "hola", new Date("2026-11-13T10:00:00Z"))).toEqual(m("user", "hola"));
  });
});

describe("requestTurns", () => {
  it("sends the history word for word, without the time", () => {
    const chat = [m("user", "a"), m("assistant", "  b\n"), m("user", "c")];
    expect(requestTurns(chat)).toEqual([
      { role: "user", text: "a" },
      { role: "assistant", text: "  b\n" },
      { role: "user", text: "c" },
    ]);
  });

  it("leaves out a stopped answer with nothing written, with its question", () => {
    const chat = [m("user", "a"), m("assistant", ""), m("user", "b")];
    expect(requestTurns(chat)).toEqual([{ role: "user", text: "b" }]);
  });

  it("leaves out a notice with its question, but keeps a clarifying question", () => {
    const found = { ...m("assistant", "No encontré nada sobre eso en tus notas."), notice: "nothing_found" };
    const ask = { ...m("assistant", "¿De quién hablas?"), notice: "clarify" };
    expect(requestTurns([m("user", "a"), found, m("user", "b")])).toEqual([{ role: "user", text: "b" }]);
    expect(requestTurns([m("user", "a"), ask, m("user", "b")]).map((t) => t.text)).toEqual(["a", "¿De quién hablas?", "b"]);
  });

  it("keeps the last messages of a very long chat, starting with a question", () => {
    const chat = Array.from({ length: MAX_HISTORY + 3 }, (_, i) => m(i % 2 === 0 ? "user" : "assistant", `t${i}`));
    const turns = requestTurns(chat);
    expect(turns.length).toBeLessThanOrEqual(MAX_HISTORY);
    expect(turns[0].role).toBe("user");
    expect(turns.at(-1)?.text).toBe(`t${MAX_HISTORY + 2}`);
  });
});

describe("splitTimes", () => {
  it("separates the cited times", () => {
    expect(splitTimes("Lo dijo Ana [12:40] y se acordó [1:02:03].")).toEqual([
      "Lo dijo Ana ",
      { clock: "12:40", secs: 760 },
      " y se acordó ",
      { clock: "1:02:03", secs: 3723 },
      ".",
    ]);
  });

  it("leaves other brackets as text", () => {
    expect(splitTimes("[ ] tarea [x]")).toEqual(["[ ] tarea [x]"]);
    expect(splitTimes("")).toEqual([]);
  });
});

describe("trailingTimes", () => {
  it("takes the times that close a line", () => {
    expect(trailingTimes("**Escucha frecuente**: ayuda mucho [00:40]")).toEqual({
      text: "**Escucha frecuente**: ayuda mucho",
      times: [{ clock: "00:40", secs: 40 }],
    });
    expect(trailingTimes("Lo repitió — [01:20], [02:05].")).toEqual({
      text: "Lo repitió",
      times: [
        { clock: "01:20", secs: 80 },
        { clock: "02:05", secs: 125 },
      ],
    });
  });

  it("leaves times in the middle and lines made only of times", () => {
    expect(trailingTimes("En [00:10] habló Ana.")).toEqual({ text: "En [00:10] habló Ana.", times: [] });
    expect(trailingTimes("[00:10]")).toEqual({ text: "[00:10]", times: [] });
  });
});

describe("unaskedSuggestions", () => {
  it("drops the ones already asked", () => {
    const options = [
      { id: "a", label: "Uno" },
      { id: "b", label: "Dos" },
    ];
    expect(unaskedSuggestions(options, [m("user", "Uno"), m("assistant", "Dos")])).toEqual([{ id: "b", label: "Dos" }]);
  });
});

describe("messageTime", () => {
  it("is empty without a valid date", () => {
    expect(messageTime(undefined)).toBe("");
    expect(messageTime("nope")).toBe("");
    expect(messageTime("2026-11-13T10:00:00.000Z")).toMatch(/\d/);
  });
});

describe("streamingView", () => {
  it("hides an open bold and a half-written time at the end", () => {
    expect(streamingView("Dijo **Ana")).toBe("Dijo Ana");
    expect(streamingView("**Ana** dijo")).toBe("**Ana** dijo");
    expect(streamingView("Lo dijo en [01:")).toBe("Lo dijo en ");
    expect(streamingView("Lo dijo en [01:20]")).toBe("Lo dijo en [01:20]");
  });
});

describe("all-notes chat helpers", () => {
  const now = new Date(2026, 10, 13, 18, 5, 9);

  it("dates and ids are local", () => {
    expect(localDate(now)).toBe("2026-11-13");
    expect(newChatId(now)).toBe("2026-11-13_18-05-09");
  });

  it("titles are the first question, cut at a word", () => {
    expect(chatTitle("  ¿Qué dijo   Ana?\n")).toBe("¿Qué dijo Ana?");
    const long = chatTitle("Dame un resumen de todas las reuniones con Jeff Chen sobre el proyecto Atlas y sus retrasos");
    expect(long.length).toBeLessThanOrEqual(TITLE_CHARS + 1);
    expect(long.endsWith("…")).toBe(true);
    expect(long).not.toMatch(/\s…$/);
  });

  it("groups chats by day, keeping their order", () => {
    const chats = [
      { id: "a", updated_at: new Date(2026, 10, 13, 9).toISOString() },
      { id: "b", updated_at: new Date(2026, 10, 12, 23).toISOString() },
      { id: "c", updated_at: new Date(2026, 10, 9, 10).toISOString() },
      { id: "d", updated_at: new Date(2026, 9, 1).toISOString() },
      { id: "e", updated_at: "raro" },
    ];
    expect(chatGroups(chats, now).map((g) => [g.group, g.chats.map((c) => c.id).join("")])).toEqual([
      ["today", "a"],
      ["yesterday", "b"],
      ["week", "c"],
      ["older", "de"],
    ]);
  });

  it("finds every form of citation", () => {
    const parts = splitCitations("Ana [Nota 2, 12:40] y [note 1 · 1:02:03], ver [Nota 3]; luego [00:05] y [enlace].");
    expect(parts.filter((p) => typeof p !== "string")).toEqual([
      { raw: "[Nota 2, 12:40]", n: 2, clock: "12:40", secs: 760 },
      { raw: "[note 1 · 1:02:03]", n: 1, clock: "1:02:03", secs: 3723 },
      { raw: "[Nota 3]", n: 3, clock: null, secs: null },
      { raw: "[00:05]", n: null, clock: "00:05", secs: 5 },
    ]);
    expect(parts.filter((p) => typeof p === "string").join("|")).toBe("Ana | y |, ver |; luego | y [enlace].");
  });

  it("only checked citations count", () => {
    const checked = [{ n: 2, at: 760 }, { n: 3, at: null }];
    expect(isCheckedCitation(checked, 2, 760)).toBe(true);
    expect(isCheckedCitation(checked, 2, 800)).toBe(false);
    expect(isCheckedCitation(checked, 3, null)).toBe(true);
    expect(isCheckedCitation(checked, 1, null)).toBe(false);
  });

  it("shows every note given, by its cited moments or once", () => {
    const notes = [
      { n: 1, id: "a", title: "A", date: "2026-11-01" },
      { n: 2, id: "b", title: "B", date: "2026-11-02" },
    ];
    const chips = sourceChips(notes, [{ n: 2, at: 90 }, { n: 2, at: 30 }, { n: 2, at: 90 }, { n: 2, at: null }]);
    expect(chips.map((c) => `${c.id}@${c.at}`)).toEqual(["a@null", "b@30", "b@90"]);
  });

  it("hides a citation still being written", () => {
    expect(streamingCitesView("Lo dijo Ana [Nota 2, 12:")).toBe("Lo dijo Ana ");
    expect(streamingCitesView("Lo dijo Ana [No")).toBe("Lo dijo Ana ");
    expect(streamingCitesView("Lo dijo Ana [Nota 2, 12:40]")).toBe("Lo dijo Ana [Nota 2, 12:40]");
  });
});

describe("trailingCitations", () => {
  it("takes the citations that close a line", () => {
    const { text, cites } = trailingCitations("Bocetos de las pantallas [Nota 1, 01:10], [Nota 2].");
    expect(text).toBe("Bocetos de las pantallas");
    expect(cites.map((c) => c.raw)).toEqual(["[Nota 1, 01:10]", "[Nota 2]"]);
  });

  it("leaves a line without them, or made only of them, as it is", () => {
    expect(trailingCitations("Sin citas.")).toEqual({ text: "Sin citas.", cites: [] });
    expect(trailingCitations("[Nota 1, 00:10]").cites).toEqual([]);
    expect(trailingCitations("Un [enlace]").cites).toEqual([]);
  });
});

describe("homeSuggestions", () => {
  // Friday 13 Nov 2026, 18:00 local: the week started on Monday the 9th.
  const now = new Date(2026, 10, 13, 18, 0);
  const at = (/** @type {number} */ d, h = 10, names = /** @type {string[]} */ ([])) => ({
    created_at: new Date(2026, 10, d, h).toISOString(),
    speaker_names: names,
  });
  const first = () => 0;
  /** The kind of each suggestion, to test which show regardless of the phrasing. */
  const kinds = (/** @type {{ id: string }[]} */ list) =>
    list.map((s) => (s.id === "personNamed" ? "fixed" : Object.entries(HOME_POOLS).find(([, ids]) => ids.includes(s.id))?.[0]));

  it("shows nothing without notes", () => {
    expect(homeSuggestions([], now)).toEqual([]);
  });

  it("only offers the days that have notes, and always the last meeting", () => {
    expect(kinds(homeSuggestions([at(12)], now, first))).toEqual(["yesterday", "week", "latest"]);
    expect(kinds(homeSuggestions([at(2)], now)).sort()).toEqual(["latest", "latest", "latest"]);
  });

  it("fills the card with other phrasings, never the same one twice", () => {
    for (let seed = 0; seed < 50; seed++) {
      const list = homeSuggestions([at(10)], now, seededRandom(seed));
      expect(list).toHaveLength(3);
      expect(new Set(list.map((x) => x.id)).size).toBe(3);
      expect(kinds(list).every((k) => k === "week" || k === "latest")).toBe(true);
    }
  });

  it("always shows the last meeting with someone first, whatever rotates", () => {
    const notes = [at(13, 10, ["Jeff"]), at(12, 10, ["Ana"])];
    for (let seed = 0; seed < 50; seed++) {
      const list = homeSuggestions(notes, now, seededRandom(seed));
      expect(list).toHaveLength(3);
      expect(list[0].id).toBe("personNamed");
      expect(["Jeff", "Ana"]).toContain(list[0].name);
    }
  });

  it("asks about a second person by another name", () => {
    const list = homeSuggestions([at(2, 10, ["Jeff", " ", "Ana"])], now, first);
    expect(list.slice(0, 2)).toEqual([{ id: "personNamed", name: "Jeff" }, { id: "personPending", name: "Ana" }]);
  });

  it("takes the names from the latest notes that have names", () => {
    const notes = [...Array.from({ length: 6 }, () => at(2)), at(1, 10, ["Jeff"])];
    expect(homeSuggestions(notes, now, first)[0]).toEqual({ id: "personNamed", name: "Jeff" });
    const many = [at(5, 10, ["A"]), at(4, 10, ["B"]), at(3, 10, ["C"]), at(2, 10, ["Luis"])];
    for (let seed = 0; seed < 50; seed++) expect(homeSuggestions(many, now, seededRandom(seed))[0].name).not.toBe("Luis");
  });

  it("gives the same picks for the same seed", () => {
    const notes = [at(13, 10, ["Jeff", "Ana"]), at(12)];
    expect(homeSuggestions(notes, now, seededRandom(7))).toEqual(homeSuggestions(notes, now, seededRandom(7)));
  });

  it("counts the week from Monday", () => {
    const monday = new Date(2026, 10, 9, 9, 0);
    const shown = kinds(homeSuggestions([at(8, 20)], monday, first));
    expect(shown).toContain("yesterday");
    expect(shown).not.toContain("week");
  });

  it("ignores dates it can't read", () => {
    expect(kinds(homeSuggestions([{ created_at: "raro" }], now))).toEqual(["latest", "latest", "latest"]);
  });
});

describe("seededRandom", () => {
  it("repeats for a seed and stays in [0, 1)", () => {
    const a = seededRandom(42);
    const b = seededRandom(42);
    for (let i = 0; i < 100; i++) {
      const x = a();
      expect(x).toBe(b());
      expect(x).toBeGreaterThanOrEqual(0);
      expect(x).toBeLessThan(1);
    }
  });
});

describe("lastAnswerNotes", () => {
  const note = (n, id, title) => ({ n, id, title, date: "2026-11-09" });
  const notes = [note(1, "a", "Notas del 5 nov, 18:01"), note(2, "b", "Notas del 9 nov, 16:01"), note(3, "c", "Vídeo")];
  const user = { role: "user", text: "¿Cuál fue la última reunión?", at: "" };

  it("is null with no answer that had notes", () => {
    expect(lastAnswerNotes([user])).toBeNull();
    expect(lastAnswerNotes([user, { role: "assistant", text: "¿De quién hablas?", at: "", notice: "clarify" }])).toBeNull();
  });

  it("keeps the notes the answer cited or named, else all", () => {
    const named = { role: "assistant", text: "Fue la reunión «Notas del 9 nov, 16:01».", at: "", notes, citations: [] };
    expect(lastAnswerNotes([user, named])).toEqual(["b"]);
    const cited = { ...named, text: "Combo sale el jueves [Note 1, 02:10].", citations: [{ n: 1, at: 130 }] };
    expect(lastAnswerNotes([user, cited])).toEqual(["a"]);
    expect(lastAnswerNotes([user, { ...named, text: "Hablaron de Combo." }])).toEqual(["a", "b", "c"]);
  });

  it("skips a question asked back after the answer", () => {
    const named = { role: "assistant", text: "«Notas del 9 nov, 16:01»", at: "", notes, citations: [] };
    const back = { role: "assistant", text: "¿Qué tarea?", at: "", notice: "clarify" };
    expect(lastAnswerNotes([user, named, user, back])).toEqual(["b"]);
  });
});
