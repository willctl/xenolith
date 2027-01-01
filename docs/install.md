# Install and maintain Xenolith

Use the [quick installer](../README.md#install) for a local library.
To inspect the files or change tool approvals, [install from an archive](#install-from-an-archive).
A computer that only needs access to a server can [pair as a client](clients.md#pair-an-app).

## Where to find a build

| Platform | Published build | Archive label |
| --- | --- | --- |
| Windows x64 | [2.11.0](https://github.com/willctl/xenolith/releases/tag/xenolith-v2.11.0) | `win32-x64` |
| Linux x64 | [2.11.0](https://github.com/willctl/xenolith/releases/tag/xenolith-v2.11.0) | `linux-x64` |
| Apple silicon or Intel Mac | [2.11.0](https://github.com/willctl/xenolith/releases/tag/xenolith-v2.11.0) | `darwin-arm64` or `darwin-x64` |

These guides describe the source on `main`, which can be ahead of the
latest release. You can also [build from source](development.md#build-and-check).

## Install from an archive

1. Download the archive for your platform from the table above.
2. Check the archive against `SHA256SUMS`. The notes on the release page
   include platform requirements and verification commands.
3. Extract it. In the extracted directory, run `./xenolith install` on
   macOS or Linux, or `.\xenolith.exe install` in Windows PowerShell.
   Append `--no-approve` to keep tool approval under your control.

Use a regular terminal on Windows. A terminal inside a packaged app can
redirect files to storage the service cannot see. Windows asks for permission
to register the service on the first install.

## Use the CLI

Open a new terminal after installation. Run `xenolith doctor` to check
the install or `xenolith pair` for a one-time browser code.

- On Windows the installer adds the runtime directory to your user PATH.
  Close the terminal application first so new shells inherit the change.
- On macOS and Linux it links `~/.local/bin/xenolith` and adds that directory to
  your login profile if needed. Until the next login you can run
  `~/.local/bin/xenolith pair`. If the link name is taken, use the runtime
  path printed by the installer. Uninstall removes only the managed entries.

## Installer options

| Option | Effect |
| --- | --- |
| `--wiki-dir <path>` | Choose the Markdown folder. |
| `--port N` | Choose the local HTTP port. |
| `--https`, `--listen`, `--cert`, `--key` | [Serve browsers and apps directly over HTTPS](clients.md#host-without-a-proxy). Supply all four together. |
| `--no-https` | Remove the optional HTTPS listener. |
| `--client <https-url>` | [Use the library on another computer](clients.md#install-a-client) and make none here. `--pair` asks for a new code. |
| `--windows-apps` | In WSL with `--client`, [connect the Windows apps too](clients.md#windows-apps-with-a-client-in-wsl). |
| `--server` | [Host a library](clients.md#run-a-server-for-other-computers) without the tray or local apps. `--keep-service` leaves your own systemd units alone. |
| `--no-approve` | Skip automatic tool approval in the supported apps. Unattended calls can fail without permission. |
| `--approve` | Restore automatic approval after opting out. |

The installer tests the local connections and reports any app it could
not configure. Close Claude Desktop before installing so it can update
the app's configuration. Approve Codex hooks in the app or through `/hooks`.
Open Grok Build once before installing so the installer can find it. The
same goes for `grok`.
[Files and service accounts](operations.md) lists what the installer changes.

## Native plugins

Use **one installation method per app**. The installer in this checkout
registers a local marketplace, `xenolith-local`, and pins the plugin commands
to the installed executable. If Xenolith already works, keep that registration.
Running the commands below as well would add a second copy.

### Plugin only

Use this option on a fresh profile with the `xenolith` executable on the
app's PATH. Check `xenolith --version` first. The plugin starts `xenolith serve`
and runs the session hooks. It provides no server or credentials. For a remote
library, [pair with automatic projects](projects.md#give-workers-automatic-project-access)
first. Ordinary remote grants use the [manual commands](clients.md#pair-an-app).

For Claude Code, run

```sh
claude plugin marketplace add willctl/xenolith
claude plugin install xenolith@xenolith
```

For Codex, run

```sh
codex plugin marketplace add https://github.com/willctl/xenolith.git
codex plugin add xenolith@xenolith
```

For the `grok` command, run

```sh
grok plugin marketplace add willctl/xenolith
grok plugin install xenolith --trust
```

These commands rewrite `~/.grok/config.toml` without its comments. The
installer keeps them.

Start a new session. In Codex, open `/hooks` and review `SessionStart` and
`Stop`. Codex can request another review when plugin files change. Claude
Code also runs `PreToolUse` to check the caller's role. Ordinary Claude
Desktop chats use their own MCP registration.

### Grok Build

Grok Build is a desktop app, formerly Cursor, and a `grok` command. The
installer connects each one it finds.

| | Plugin | Tool approval |
| --- | --- | --- |
| Desktop app | Claude Code's, if it's installed and turned on. Otherwise a copy in `~/.cursor/plugins/local/xenolith` | Set it in the app. The installer doesn't change it. |
| `grok` | A copy in `~/.grok/plugins/xenolith`, turned on in `~/.grok/config.toml` | `mcp__xenolith` in `permission.allow`, unless you install with `--no-approve` |

The app loads Claude Code's plugins when `Include Third-Party Plugins, Skills,
and Other Configs` is on in its settings. Keep it on if you use both apps.
A second copy would load Xenolith twice, so the installer keeps only one.
After you add or remove the Claude Code plugin, run `xenolith update --reinstall`.

The installer leaves a `xenolith` server you added to `~/.cursor/mcp.json`
or `~/.grok/config.toml` as it is, and adds no plugin beside it.

### Check for duplicates

Run `xenolith doctor` to check user registrations, launcher paths and saved
approval records. Codex shows current trust in `/hooks`. If you see duplicate
commands, check the user and project settings for a second plugin, a direct
MCP entry or manually added hooks. Remove only the redundant registration.
The installer keeps a matching pair of Codex user hooks in place and omits
those hooks from its plugin. It stops on an incomplete pair or conflicting
commands before replacing the runtime.

## Update or repair

| Task | Command |
| --- | --- |
| Check for a newer release | `xenolith update --check` |
| Install it and keep the current settings | `xenolith update` |
| Check app connections | `xenolith doctor` |
| Reconnect apps after a configuration change | `xenolith update --reinstall` |

Version 2.6.0 and earlier look for updates in a different repository and
report that they are up to date. To move from one of them, run the
[quick installer](../README.md#install) once. It keeps your settings and library.

[Paired clients](clients.md#open-sessions-during-an-update) can switch
versions during a session. Restart apps to load changes to the plugin
itself or to a local library's stdio server. Updates keep your tool
approval choice.

If `xenolith doctor` reports a pending folder upgrade, preview it with
`xenolith upgrade`. Back up the library before applying it with
`xenolith upgrade --run`.

## Uninstall

Run `xenolith uninstall` to remove the tray startup entries, plugins,
managed instructions and app connections. It leaves the library, programs,
configuration and curator sign-in on disk. Review [where files live](operations.md#what-goes-where)
before removing any remaining data.
