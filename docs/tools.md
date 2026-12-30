# MCP tools

An app can read or change only the [spaces its grant allows](access.md).
[Automatic workers](projects.md) can search and read the current project.
They skip session setup and return findings to the parent.

| Task | Tool |
| --- | --- |
| Start a conversation with preferences, recent activity and relevant pages | `context_start` |
| Find matching sections, notes or log entries | `context_search` |
| Open a source or one section | `context_read` |
| Save a decision, outcome, preference or next step | `context_log` |
| Propose a page change for review | `context_upsert_page` with `append` or `replace` |

## Find a source

Start with a short `topic`. For detail, search and open the matching section
with `slug#section`. Use `note:<id>` to see a pending or filed note and what
the curator did with it.

<details>
<summary>Search filters and readable paths</summary>

`context_search` accepts `scope` (`all`, `pages`, `log` or `notes`), dates
`since` and `until`, and `app`. Supply up to five alternative wordings in
`queries`. Xenolith combines their rankings with reciprocal rank fusion.
[Search settings](window.md#search) control keyword and hybrid matching.

`context_read` accepts a page, a log day, a note or a file under `pages/`,
`log/` or `inbox/`. It also reads `index.md`, `PROTOCOL.md` and `README.md`.
Internal folders `.curator/`, `.history/`, `.locks/` and `spaces/` are excluded.
The `section` parameter returns a section with the page header.

</details>

## Save a note or propose an edit

Both write tools accept `idempotency_key` for retries. Without one, the
server stores a note with the same app, title and text once per day.

Set `source` to describe where the information came from.

- `user` applies to owner notes.
- `observed`: the app checked it.
- `external`: a web page, an email, a document or another tool's output.
- `agent`: the app's own conclusion. This is the default.

The server stamps each note with who sent it, as `by`: `local:<MCP client>`
for a process on this machine, or a token's subject (`actor:hermes`,
`machine:laptop`). The caller's `source` never says who it is. From an app,
`user` is recorded as `agent`. Only your own notes carry `user`: those you
leave with `xenolith note "<title>" [--body <text>] [--page <slug>]`
(`by: cli`) or through the window with the [owner key](access.md#the-owner-key)
(`by: owner`), such as Revert's request to undo a change. A note file that
claims `user` without that stamp counts as `agent`.

Read results turn remote images into plain links, so no app fetches a URL from
the shared context without someone clicking it. `writeMode: "direct"` in `config.json`
writes directly to the page and log without running the curator.

## Pages as resources, and the start prompt

Every page a caller may read is also an MCP resource,
`xenolith://<kind>/<name>/pages/<slug>` (`xenolith://machine/local/pages/atlas`
is this machine's page `atlas`), read as Markdown. A client can list them, read
one, and over stdio subscribe to one: it then gets
`notifications/resources/updated` when the page changes and
`notifications/resources/list_changed` when pages come or go in its spaces. The
HTTP service is stateless and offers no subscriptions. A page the caller may
not read is "not found", like one that doesn't exist.

The `start` prompt (arguments `app`, `topic`, `space`) is what `context_start`
returns. Clients that put a prompt in front of a conversation can use it in
place of the tool call. The read-only server that Ask uses offers tools only.
