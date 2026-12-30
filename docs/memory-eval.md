# Test memory behavior

Run these commands from the repository root with a development build.
Each evaluation works on a temporary copy of a fictional library.

| Check | Command | What to inspect |
| --- | --- | --- |
| Retrieval and filing | `npm run eval` | Evidence recall, rank, expected page edits and refusals |
| Harder queries | `npm run eval -- --set synthetic-hard --tier search` | Where the first supporting result appears |
| Behavior suites | `npm test` | The real CLI, service, installer and UI with simulated inputs |

## Live evaluations

Live calls use the signed-in model account and may incur charges. Use an isolated
home and a test account. Keep the installed service and its credentials separate.

- Use `--live` for Ask and curator evaluations. Check source reads, citations
  and whether Ask declines to answer when evidence is missing.
- `node scripts/stale-eval.mjs` checks [replaced facts](stale-facts.md).
- `node scripts/drift-eval.mjs` checks what survives repeated filing and whether
  an untrusted note can introduce a false claim.
- `node scripts/start-eval.mjs` compares the context and token cost of two builds.

Keep reports under `.tmp/` and private question sets in `eval/local/`.
Commit only synthetic fixtures. Never commit a real library or model transcript.
