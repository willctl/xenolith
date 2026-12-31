# Xenolith user guide

[Install Xenolith](install.md) on the computer that holds your library.
If you already have a server, [pair a browser](access.md#pair-a-browser)
to open the library or [install a client](clients.md#install-a-client) to use it in your apps.

## Find or check a note

| Question | Where to look |
| --- | --- |
| I remember a phrase. Where did I write it? | [Search](window.md#search) returns matching sections. |
| Why did we make this decision? | [Ask](window.md#ask-agentic-search) answers with links to the pages it used. |
| Did the agent save my note? | [Inbox](window.md#inbox-and-settings) shows notes waiting for filing. |
| What did a session look up? | [Sessions](window.md#history-and-sessions) groups memory calls by conversation or connection. |
| Why did a page change? | [History](window.md#history-and-sessions) shows edits by day. [Revert or forget](curator.md#revert-or-forget) explains your options. |

## Decide who can read and write

- [Review changes before filing](curator.md#approval-and-safeguards) or [pause the curator](window.md#inbox-and-settings).
- [Limit subagents to the current project](projects.md) or [grant access to a space](access.md).
- [Host one library over HTTPS](clients.md#host-without-a-proxy) or [sync selected spaces between libraries](sync.md).

## Maintain the library

[Find files and logs](operations.md) · [Recover a connection](clients.md#recovering-a-remote-connection) · [Update or repair](install.md#update-or-repair) · [Security](../SECURITY.md)

<details>
<summary>For developers and tool authors</summary>

- [MCP tools](tools.md) · [Client protocol](../protocol/PROTOCOL.md) · [Markdown format](../FORMAT.md)
- [Build and test](development.md) · [Implementation checks](invariants.md) · [Sync protocol](sync-design.md)
- [Evaluate retrieval](memory-eval.md) · [Check for outdated facts](stale-facts.md)

</details>
