---
paths: ["src-tauri/src/chat/**"]
---
# chat

## Purpose
Answers questions about one note (the note's «Chat» tab) or about all of them (the «Chat» page), on the computer with the summary's model or with the user's own AI key. Plan: `docs/plan-chat.md`.

## Map
- Public API: `src-tauri/src/chat/all.rs`, `src-tauri/src/chat/commands.rs`, `src-tauri/src/chat/local.rs`, `src-tauri/src/chat/mod.rs`, `src-tauri/src/chat/store.rs`
- Files: 11. Most imported: `src-tauri/src/chat/mod.rs`, `src-tauri/src/chat/local.rs`, `src-tauri/src/chat/search.rs`, `src-tauri/src/chat/all.rs`, `src-tauri/src/chat/cloud.rs`, `src-tauri/src/chat/prompt.rs`, `src-tauri/src/chat/query.rs`, `src-tauri/src/chat/commands.rs` (+3 more)
- Used by: src-tauri/src (5)
- Depends on: src-tauri/src (21)
- `commands.rs`: Tauri commands `note_chat`, `notes_chat`, `chat_stop` (called from `src/utils/api.js`); `store.rs` adds `chats_*` for saved chats.
- `mod.rs`: what both engines share: messages (`Role`, `Turn`), stopping an answer, streaming in whole characters.
- `local.rs` + `session.rs`: the on-device engine (worker thread, model kept loaded, prompt memory reused).
- `cloud.rs`: the user's-key engine (same services, key and consent as `summary_cloud.rs`), SSE parsed by hand.
- `prompt.rs`: the one-note conversation, and what to do when the note doesn't fit the context.
- `all.rs` + `query.rs` + `search.rs`: the all-notes chat: read the question, pick notes from the BM25 `Index`, build the context, check citations.
- `bench.rs`: question bench, test code only, run by hand (see its header).

## How it works
- One note: `note_chat` builds the system prompt from the note (`prompt.rs`) and streams the answer from `local` or `cloud` through a Tauri channel.
- All notes: the model first reads the question into a small JSON (`query.rs`: detail / overview / can't tell, topic words, people, dates). `all.rs` filters notes by person and date, then words, and builds blocks that look like the one-note chat (summary first, then whole stretches of conversation). The model answers, and only citations that match what it was given are returned as sources.
- `warm()` builds the index on its own thread at app start so the first question doesn't wait.
- Saved chats are JSON files in `~/Library/Application Support/lingora/chats/`, written through the notes' `read_note` / `write_note`.

## Decisions
- 2026-11-13 Ambiguous questions are never guessed: two people with the same name, an unknown name or nothing to go on return a `Notice` and the model writes nothing (premise of the plan, `all.rs`).
- 2026-11-13 Search is a hand-written BM25 and the SSE stream is read by hand: no extra crates (header comments of `search.rs` and `cloud.rs`).
- 2026-11-13 The local model stays loaded and frees itself after 3 min idle (`IDLE`), before a summary and on quit, because a chat asks every few seconds (`local.rs`).
- The corrections over the model's reading (`named_day`, `is_follow_up`, `refine`) only know Spanish and English; why, in `docs/plan-chat.md` §2.8.

## Traps
- The local worker holds the summary's `BUSY` while it has the model: chat and summary must never load it twice. `summarizer.rs` calls `chat::local::stop()` before summarizing (this is the `chat/local ↔ summarizer` cycle frozen in the baseline).
- Qwen3.5's memory is partly recurrent and llama.cpp can't trim its end: the memory is only extended or cleared, never trimmed. Answers stay as the model's own tokens, not re-tokenized. One-off requests (reading the question) go in `ASIDE_SEQ` and are removed after, so they don't clear `MAIN_SEQ`.
- Saved chats go through the notes' storage on purpose: whatever changes how notes are stored (encryption) must change chats too.
- `chat/commands.rs` uses `crate::AppState` from `lib.rs`: frozen in the baseline as an upward import.
