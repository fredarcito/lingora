# Review checklist

Used by the `reins-reviewer` agent and by `reins review`. Short and general on purpose. A team adds its own items in
`.reins/review/checklist.md` (accessibility, translations, its own rules): they are added to these, not instead.

- [ ] `reins check` passes: no new violations, baseline didn't grow (or the PR says why).
- [ ] Imports respect layers and domains; other domains are used through their public API.
- [ ] The change does what the task asked, nothing more. Unrelated improvements went to the backlog.
- [ ] Shared contracts (exported functions, hooks, props) changed only on purpose, with their callers updated.
- [ ] Error and empty states are handled where the user can reach them.
- [ ] Tests cover the new behavior, or the delivery says what wasn't tested.
- [ ] Module notes updated if a durable decision or trap was found.
- [ ] No commits, no `--no-verify`, no secrets in the diff.
- [ ] Outside input and permissions: what a user, a request, a URL, an API answer or a file brings is checked before it decides anything; nothing new (endpoint, role, token, tool) can do more than it says.
- [ ] Unusual values: empty, null, very long, duplicated, a number as text, another time zone or language (an empty list from the API, a 200-character name, a date shown a day off).
- [ ] Failure halfway: a step that fails, times out or runs twice leaves no half-done state (data half saved, a double submit, a retry that charges twice).
- [ ] Concurrency and order: two at once, or answers out of order (two requests on one record, a stale response over a newer one).
- [ ] Security: no secret, token or personal data in code, logs, URLs or the browser; a value from outside never reaches HTML, a redirect or a query unchecked; a new route or action keeps the sign-in and permission checks of its neighbours.
- [ ] Cost as data grows: no request or query per item in a loop, no work on every keystroke or render that could wait, no whole list loaded without a limit or page (a list of candidates that is 20 today and 20,000 next year).
- [ ] State kept between runs: what is saved for next time (a cache, local storage, a stored marker or file, a database row) means the same on the next run, a retry or a run that saw only part of the work; a later run that sees less does not overwrite what an earlier one decided.
