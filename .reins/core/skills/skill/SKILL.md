---
name: skill
description: Create a team skill for this repo in .reins/skills/ (a recipe the agent follows, like creating a component the repo's way). Use it when the person asks to create, add or write a skill, a workflow, a recipe or a slash command.
---
# Create a skill

A skill is a recipe the agent follows inside the conversation. Team skills live in `.reins/skills/<name>/SKILL.md`; `npx reins sync` generates `.claude/skills/reins-<name>/` for Claude Code. Never write into generated files by hand.

1. Skill or agent? A skill fits work that needs the conversation's context or the person's OK along the way (create a component, a hotfix, a release). Work that can be handed over in one sentence and returns a result (write the missing tests, audit a folder) is an agent: propose the `agent` skill instead, and stop.
2. Agree on the skill with the person before writing it. Ask only what you can't infer:
   - **Job:** one sentence. If it needs "and", it is probably two skills.
   - **When it is used:** the requests that should load it ("create a component", "start a hotfix").
   - **Steps:** what the agent does, in order, and where it stops for the person's OK.
   - **Inputs:** what it asks for when the request doesn't say (a name, an area).
3. Check it doesn't exist already: `ls .reins/skills/ .reins/core/skills/`. If one almost fits, propose changing it instead; to change a reins skill, copy its folder from `.reins/core/skills/` to `.reins/skills/` with the same name.
4. Pick the name: short, kebab-case, an action or a thing (`new-component`, `hotfix`). A new skill's name is unique in `.reins/skills/` and `.reins/core/skills/`; a copy of a reins skill keeps its name (step 3). It is typed as `/reins-<name>`.
5. Write `.reins/skills/<name>/SKILL.md` with this shape:
   ```markdown
   ---
   name: <name>
   description: "<what it does and when to use it: the requests that should load it>"
   ---
   # <Title>

   1. <ask only what you can't infer>
   2. <the steps, with the repo's real paths and conventions; point to `.reins/notes/` instead of copying them>
   3. <check: `npx reins check` and the tests of what it created>
   4. <tell the person what was done>
   ```
   The `description` decides when the agent loads it: name the requests, not only the topic. Keep it in double quotes, and inside them write a `"` as `\"` and a `\` as `\\`: an unquoted `: `, a bare `"` or a lone `\` breaks the YAML, and sync skips the skill with a warning. Keep the skill short (under 40 lines): it is read every time it runs. Rules already in `AGENTS.md` or the notes don't need repeating; point to them.
6. Run `npx reins sync`, then `npx reins sync --check` (0 differences).
7. Tell the person what exists, from the files, not from sync's exit code:
   - always: `.reins/skills/<name>/SKILL.md`, and that the workflows line of `AGENTS.md` points other agents (Codex, Cursor…) to `.reins/skills/`;
   - only if `.claude/skills/reins-<name>/SKILL.md` exists: the Claude Code command `/reins-<name>`. Not there because the repo turned Claude Code files off (`--skip-claude`) → say so, and that `npx reins sync --claude` turns them back on;
   - committing `.reins/skills/<name>/` gives it to the whole team. `.claude/` committed too → commit `.claude/skills/reins-<name>/` with it; `.claude/` gitignored → each teammate runs `npx reins sync --local` (installing dependencies usually does it, and `reins check` says so when it is missing).
