---
name: agent
description: Create a provider-neutral agent definition for this repo in .reins/agents/, and optionally generate a Claude Code wrapper. Use it when the person asks to create, add or design an agent (a reviewer, an explorer, a tester, a migration helper…).
---
# Create an agent

Agent definitions live in `.reins/agents/<name>.md` as plain Markdown. They are the provider-neutral source; `npx reins sync` can also generate a Claude Code wrapper in `.claude/agents/reins-<name>.md`. Never write into generated adapter files by hand.

1. Agree on the agent with the person before writing it. Ask only what you can't infer:
   - **Job:** one sentence. If it needs "and", it is probably two agents.
   - **When it is used:** which task or moment (large tasks only? at the end? on request?).
   - **What it returns:** a list of findings, a plan, a report file…
   - **What it may do:** read-only, or can it edit files? Default to read-only.
2. Check it doesn't exist already: `ls .reins/agents/`. If an existing agent almost fits, propose changing it instead.
3. Pick the name: short, kebab-case, a role (`tester`, `migration-planner`), unique in `.reins/agents/`.
4. Write `.reins/agents/<name>.md` with this shape (see `.reins/agents/reviewer.md` and `explorer.md`):
   ```markdown
   ---
   name: <name>
   description: <what it does and when to use it, in one or two sentences>
   permissions: read-only            # or: edits files
   tools: [Read, Grep, Glob]         # the fewest that do the job; add Bash only if it must run commands, Edit/Write only if it edits
   ---
   # <Name>

   **Role:** <the job>. <what it never does: never commits, never pushes, never edits if read-only>.

   **When:** <the moment it is used>.

   **How:**
   1. <steps, using the repo's own sources: `.reins/notes/`, `npx reins scope`, `npx reins check`>

   **Returns:** <format>. If you write a report file, write it to `.reins/progress/<branch>/<task>/<name>_<subtask>.md` (the task's folder) and reply only `done -> <path>`.
   ```
5. Keep it short (under 40 lines): it is read every time the agent runs. Rules that already live in `AGENTS.md` or the policies don't need repeating; point to them.
6. Run `npx reins sync`, then `npx reins sync --check` (0 differences).
7. Tell the person: the provider-neutral source you created, whether a Claude Code wrapper was generated, and how to use the definition in their agent client. If it should run at a fixed moment, propose one line for the team's part of `AGENTS.md` (outside the `reins:rules` block; `.reins/core/` is rewritten on every sync), for example "Before committing → launch the tester agent on the changed files (without sub-agents: follow `.reins/agents/tester.md` yourself)", and wait for approval.
