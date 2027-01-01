# ![Xenolith](docs/showcase/header.svg)

Xenolith keeps project notes in Markdown. Save a decision in Claude Code,
then ask Codex why you made it. Both apps can search the same library
through the Model Context Protocol (MCP).

The installer connects Claude Code, Claude Desktop, Codex, ChatGPT and
[Grok Build](docs/install.md#grok-build). Other MCP apps can [pair with a server](docs/clients.md#pair-an-app).

[Install](#install) · [Pair a client](#connect-another-device) · [Demo](docs/showcase/xenolith-demo.mp4) · [Guide](docs/README.md)

## Try a handoff

Once both apps use the same library, try saving a decision in Claude Code.

> Save this in Xenolith. We publish the Weekend studio photo journal weekly because daily posts left too little time to check trail conditions.

Start a new Codex session and ask a question.

> Search Xenolith. Why does Weekend studio publish weekly?

You can search a note while it's still in the [Inbox](docs/window.md#inbox-and-settings).
After the curator files it, open [History](docs/window.md#history-and-sessions)
to see which page changed.

<details>
<summary>See the example in Xenolith</summary>

<img src="docs/showcase/demo-page.png" alt="Weekend studio page with the publishing schedule under Decisions" width="340">

[Read the sample Markdown](docs/showcase/weekend-studio.md) · [How the demo was made](docs/showcase/README.md)

</details>

## Install

Run the installer on the computer that will store your files.
Already have a server? [Install a client](docs/clients.md#install-a-client) instead.

The installer checks the archive checksum and enables automatic approval
for Xenolith tools by default. To review tool requests yourself,
[install from an archive](docs/install.md#install-from-an-archive) with `--no-approve`.

<details>
<summary>macOS and Linux</summary>

```sh
curl -fsSL https://raw.githubusercontent.com/willctl/xenolith/main/install.sh | sh
```

</details>

<details>
<summary>Windows PowerShell</summary>

Open PowerShell outside your chat app.

```powershell
irm https://raw.githubusercontent.com/willctl/xenolith/main/install.ps1 | iex
```

</details>

Restart your apps, review any hook prompts and run `xenolith doctor`.
Open Xenolith from the tray or menu bar. In Settings, check that Claude Code
or Codex is signed in. The curator and Ask use that account.

[Available builds](docs/install.md#where-to-find-a-build) · [Update or remove](docs/install.md#update-or-repair)

<details>
<summary>What leaves this computer?</summary>

Keyword search runs on the computer holding the library. The curator sends selected notes and pages
to the configured model. Ask sends the question and the context it reads.
The curator can use [selected project material](docs/projects.md#how-workers-learn-from-older-pages) to write summaries for subagents.
Optional embeddings send text to a separate provider.
[Review data handling](SECURITY.md) before saving sensitive information.

</details>

## Connect another device

| What you need | Setup |
| --- | --- |
| Read and edit in a browser | [Pair a browser](docs/access.md#pair-a-browser) |
| Use one server from several computers | [Configure HTTPS](docs/clients.md#host-without-a-proxy) and [install a client](docs/clients.md#install-a-client) |
| Connect Windows apps to a client in WSL | [Install with `--windows-apps`](docs/clients.md#windows-apps-with-a-client-in-wsl) |
| Let subagents read one project's notes | [Automatic project access](docs/projects.md) |
| Work with a copy on each computer | [Sync selected spaces](docs/sync.md) |

[Build from source](docs/development.md) · [MCP tools](docs/tools.md) · [File format](FORMAT.md) · [Security](SECURITY.md) · [MIT license](LICENSE)
