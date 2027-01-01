# Using Xenolith

Open Xenolith from the tray or menu bar. For a local installation, open
[the browser window](http://127.0.0.1:47850/ui/) and [pair the browser](access.md#pair-a-browser).

| If you know | Try |
| --- | --- |
| A few words from a note | [Search](#search) for a matching section. |
| The question you want answered | [Ask](#ask-agentic-search) and check the cited pages. |
| Which session saved the note | [History and sessions](#history-and-sessions) to trace the save. |

[Library](#library-and-page-links) · [Time zone](#time-zone) · [Inbox](#inbox-and-settings) · [Start at sign-in](#start-at-sign-in)

## Search

Search for a phrase such as `trail conditions`. Xenolith ranks matching
sections with BM25 on the server. Keyword search uses no model. The
curator can add aliases to a page, so a search for `Portugal` can also
find a page about Lisbon.

For a changed fact, try asking for the current value or the value before
a particular change. Search favors current sections for present-day
questions. Subheadings inside History stay labeled as history.

Hybrid search is optional. It sends page sections and queries to OpenRouter
and an embedding provider. Requests ask for providers that neither collect
nor retain the text. Review [data handling](../SECURITY.md) before enabling it.

<details>
<summary>Set up hybrid search</summary>

Add the `search` field to `config.json`.

```json
{
  "search": {
    "embeddings": { "enabled": true, "credential": "Xenolith/OpenRouter" }
  }
}
```

Set `OPENROUTER_API_KEY` or store the named credential in Windows Credential
Manager, the macOS keychain or the Linux secret service. On Windows, the tray
checks the service account and process before passing the key over a local
pipe. The service keeps it in memory. Check `embeddings.keyAvailable` in
`/status` if searches return only keyword results.

Run `xenolith embeddings status` to check progress or
`xenolith embeddings sync` to update the index manually. The curator
processes changed sections when idle. Forget clears the vectors under
`.curator/vectors/<model>/`.

</details>

<details>
<summary>How hybrid ranking works</summary>

The default model is `google/gemini-embedding-2`. Results combine normalized
BM25 scores with the cosine similarity of each file's best section.
Semantic similarity carries more weight for questions (`weight`, 0.9)
than for keywords (`keywordWeight`, 0.5). Queries with dates use BM25.
Search falls back to BM25 if the key or network is missing or the embedding
takes longer than `queryTimeoutMs` (1,500 ms by default).

</details>

## Ask (agentic search)

Choose Ask from the window or Ask Xenolith from search results. Ask reads
matching notes, activity and pages. Open the sources in the answer to check
what it used. Choose Stop to cancel a question.

Ask uses your Claude Code or Codex sign-in. To change the model, open
Settings and find Models and sign-in. The default follows the curator.
The model can call `context_search` and `context_read` through
`xenolith serve --read-only`.

<details>
<summary>Queue limits and diagnostics</summary>

The `ask` object in `config.json` controls the queue.

| Setting | Default |
| --- | --- |
| `model` and `reasoningEffort` | Curator's model and `low` |
| `timeoutSeconds` | 180 seconds per answer |
| `maxConcurrent` | 2 questions |
| `queueSeconds` | 600 seconds to start |
| `keepDays` and `keepMax` | 14 days, up to 200 questions |

The service creates `.curator/asks/<id>/ask.json`. A worker claims it
exclusively, records steps in `events.jsonl` and writes `result.json`.
The window polls `/api/ask?id=&after=N`. Stop writes a `cancel` file.

A question shows as interrupted after 90 seconds without a heartbeat.
If new questions return HTTP 503, check `asks/worker.json` and the
[request log](operations.md#request-log). Filter for `kind: "ask"` for the
request or `proc: "ask"` and the question ID for tool calls. The service
also rejects questions it flags as containing a secret.

</details>

## Library and page links

Open a page to see its Markdown and inbound links. Choose **Page history**
to compare versions. On a page with one version, choose **Page source**.
Only the owner can open this view.

The comparison shows the text and page details that changed. Below it,
check the recorded reason and open the notes behind that edit. After a
cleanup or related correction, a shortcut can take you back up to two
versions to an edit with sources. Those notes belong to the earlier edit.
If the records or saved copies don’t match, the window shows *Source unavailable*.
You can still compare the page text. The same limit applies if Xenolith
cannot finish checking the archive within its [read budget](invariants.md).

When a page has ended, check the date above the text. Follow **Replaced by**
to the next page. The new page links back to the one it replaced.

Right-click its title to copy a link such as `xenolith://page/weekend-studio`.
Paste it into search and press Enter. The window also accepts
`xenolith::/page/weekend-studio` and `xenolith://machine/local/pages/weekend-studio`.
Opening a link from another app requires an OS handler for the scheme.

## Time zone

Settings shows the IANA time zone detected on this device. Search for a
city or enter a name such as `America/Chicago` and apply it to override
that choice in this browser or tray window. Use device restores automatic
detection. Session days and timestamps follow the selected zone, including
daylight saving time. Dates and times written without an offset in Markdown
stay as recorded.

## History and sessions

Open History to see notes and page changes by day. Select an entry to
read the text. A filed note lists its own edits and proposals. Open an
edit to see the version it produced, or follow a pending proposal to Inbox.

Filter Sessions by project, app, topic or saved title. Open a session to
see up to 100 recent successful memory calls in order. The owner can
inspect shortened search terms, match counts, pages read and saved titles.
Recent saves and reads shows up to four distinct items from the timeline.
Links open pages and notes in the personal library. Project items show
their space so a matching name can’t open the wrong page. Filter the
timeline to isolate lookups, saves, misses, repeats or subagent calls.
Only days with matching calls stay visible. Subagent search terms stay private.

<details>
<summary>Why a session may cover several chats</summary>

A conversation ID groups calls even when the client switches spaces.
Otherwise, Xenolith groups calls on one connection in one space until
the next session start. A client can reuse a connection for several chats.

The view excludes calls with neither ID, hook starts and Ask. It shows a
repository name only while an indexed source still matches.

</details>

<details>
<summary>Review repeated problems with filing and search</summary>

In History, open Curator review. Two matching events can flag a pattern,
such as duplicate notes, rejected or reversed edits, or searches with no
matches. For unsuccessful searches, open a linked session and choose
No matches to see which terms missed. A missing result may mean nobody
saved the fact.

Choose `Use this guidance` to apply a listed rule across spaces. Compare
the counts after the next filing batches. Disable the rule if it doesn't help.

The review reads up to 4 MiB from 14 days of request logs and shows up to
60 sessions. It collects no transcript. Only predefined rules are available.
`curator-guidance.json` in the state directory records the active rule IDs
and when they took effect.

</details>

## Inbox and settings

Open Inbox to find notes waiting for filing or edits waiting for approval.
Expand a change to compare the proposed text with the original. If a
proposal came from notes, **Send back** returns them to the curator for
another filing pass. For a removal request, check the list of affected
files before choosing **Redact**.

Use **Page changed** to find proposals for pages edited since the curator drafted them.
Bulk approval skips those cleanups and any that failed automatic approval.
For automatic edits, open the saved versions to see what actually changed.
**Can undo** shows changes eligible at the last check.

Use Filing settings to pause filing, change approvals or schedule cleanup.

In Settings, expand Connection details for the server address and memory
folder. Open Diagnostics to check the queue and the last run.

## Tray and menu bar

Click the icon to open the window. Right-click to see the queue, recent
activity and actions for problems such as a failed note or a missing sign-in.
The menu also opens the files and logs, pauses filing and restarts the service.

Quitting the tray leaves the service running. On Windows the tray hosts the
curator, so keep it open for automatic filing. On macOS and Linux the curator
runs independently.

## Start at sign-in

If the icon is missing on Windows 11, check the hidden tray icons first.
You can pin Xenolith under Other system tray icons in Taskbar settings.

To restore startup, open Start at sign-in and choose Repair, or run
`xenolith-tray --do repair-autostart`. Check `logs/tray.log` for the startup
source and any changes to the entries. The tray checks every two minutes
and leaves missing entries for you to repair.

<details>
<summary>Startup entries and tray commands</summary>

Windows uses a per-user `XenolithTray` logon task and a Run entry under
`HKCU`. Only the first instance stays open. macOS uses a LaunchAgent and
Linux uses XDG autostart.

For headless use, the tray takes these flags:

- `--selftest` prints the state, the start-at-sign-in entries, whether it can
  use the service's owner key, and the menu.
- `--do <action>` runs one menu action: `open-ui`, `open-wiki`, `open-index`,
  `open-logs`, `pause`, `resume`, `copy-url`, `sign-in`, `retry-dead`,
  `file-raw`, `restart-service` or `repair-autostart`.
- `--quit` stops the running tray.
- `--window` opens only the window.

</details>

[Back to the guide](README.md)
