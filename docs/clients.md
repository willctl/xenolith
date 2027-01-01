# Connect to a Xenolith server

| Client | How to connect | Access |
| --- | --- | --- |
| Browser | Run `xenolith pair` on the server and [enter the code in your browser](access.md#pair-a-browser). | Full owner access |
| Claude Code, Codex or ChatGPT | [Install a client](#install-a-client). | Personal access for the parent and project reads for workers |
| Claude Desktop or Grok Build | [Install a client](#install-a-client) and give them a code of their own. | Read or read and save notes |
| Windows apps with the client in WSL | [Install the client in WSL](#windows-apps-with-a-client-in-wsl). | The same |
| Any other MCP app | Create an app code in Settings and [run `xenolith remote connect`](#pair-an-app) on the client. | Read or read and save notes |

Keep each code in its intended client. If the server has no HTTPS address
yet, [configure HTTPS](#host-without-a-proxy) first. For a build without
pairing commands, use [manual setup](#manual-setup-and-server-configuration).

## Install a client

A client uses the library on your server. It gets the `xenolith` program, a
pairing and the plugins for its apps. It has no library, service or tray.
Client installs need Xenolith 2.8.0 or later on the client.

1. In an authenticated window on the server, open Settings, select
   `Connect an app` and choose `Pair with automatic projects`. For a computer
   that should only read, or read and save notes, choose one of those instead.
2. On the client, run the installer with your server's address and paste the
   code when it asks.

```sh
curl -fsSL https://raw.githubusercontent.com/willctl/xenolith/main/install.sh | sh -s -- --client https://memory.example:8443
```

From an [extracted release](install.md#install-from-an-archive) on any
system, run `xenolith install --client https://memory.example:8443`.

3. Restart your apps and review any hook prompts.
4. Run `xenolith doctor`. It checks the server, how long the access lasts and
   each app.

Claude Desktop and Grok Build don't say which conversation or subagent is
calling, so an automatic project pairing refuses them. Give them one ordinary
code to share, then install again to register them:

```sh
xenolith remote connect https://memory.example:8443 --app
xenolith install
```

| Task | Command on the client |
| --- | --- |
| Update the client | `xenolith update` |
| Renew access, or move to another server | `xenolith install --client <url> --pair` |
| Check the connection and every app | `xenolith doctor` |
| Remove it from the apps | `xenolith uninstall` |

Access lasts up to 30 days. In the last week, new conversations say so.
Commands that manage a library, such as `xenolith spaces`, run on the server.

### Open sessions during an update

After `xenolith update`, the installed client picks up the new program on
the next request. Claude Code finishes a pending hook and its tool call
together. Codex and ChatGPT keep their project and worker access checks.
The client repeats the connection handshake only. It never resends a save.

If the new program cannot start, the client keeps the current connection
and tries again on a later request. Reconnect once if the session started
on a client without this feature. Changes to the pairing, plugin or hook
definitions still need a reconnect or app restart.

### Windows apps with a client in WSL

Use this when Xenolith should run in WSL and your apps run on Windows. In the
distribution, add `--windows-apps`:

```sh
xenolith install --client https://memory.example:8443 --windows-apps
```

This connects the apps in WSL and the Windows ones: Claude Code, Codex and
ChatGPT, Claude Desktop and [Grok Build](install.md#grok-build). The Windows apps start the client with
`wsl.exe -d <distribution> --exec`. The Windows profile gets the plugin files
and app settings. The program and the pairing stay in WSL.

Later installs and updates keep both sides connected. Add
`--no-windows-apps` once to disconnect the Windows ones. The installer needs
`claude.exe` or `codex.exe` on the Windows PATH, and it stops if Windows has a
Xenolith of its own.

## Run a server for other computers

`xenolith install --server` sets up a library without the tray and without
connecting apps on that machine. Add the [HTTPS options](#host-without-a-proxy).
If the new version isn't healthy after an update, the installer puts the
previous programs, window files and config back and says so.

To start the service from your own systemd unit, for example to limit
its network access or to load the TLS key as a credential, run
`xenolith install --server --keep-service`. The installer then never writes or
changes a unit. Your unit must run
`xenolith-service serve --http --port <port> --exit-on-upgrade` as the same
user with `Restart=always`, so that it starts again on a new program. If you
have a user unit named `xenolith-curator.service`, the installer restarts it.

An install remembers its options. `xenolith update` on the server and on each
client is all an update takes.

## Recovering a remote connection

The standard `xenolith remote serve` client retries a temporary connection
failure once during startup or a read. A write with an uncertain outcome
is never retried automatically. Check the inbox before saving it again.
An HTTP 401 indicates a rejected app credential. A timeout alone does
not mean you need a new grant. If the host cannot launch the client,
restore the host first, then reconnect the integration.

## Host without a proxy

If you only want to open the library on the computer where Xenolith runs,
[pair a local browser](access.md#pair-a-browser). No network setup is needed.

For another device, choose an address on your private network and a DNS
name that resolves to it. You need a certificate chain for that name
that the other device trusts, plus its matching private key. Keep both
files outside the release folder. Restrict the key to the owner and the
service account. On Windows, grant `NT SERVICE\Xenolith` read access to
the files if it doesn't already have access.

Run the installer from an extracted release on the host. Substitute your
own hostname, interface address, port and PEM paths.

**Linux**

```sh
./xenolith install --https memory.example --listen 192.0.2.10:8443 \
  --cert /etc/xenolith/chain.pem --key /etc/xenolith/key.pem
```

**Windows PowerShell**

```powershell
.\xenolith.exe install --https memory.example --listen 192.0.2.10:8443 --cert C:\TLS\chain.pem --key C:\TLS\key.pem
```

Only the selected address serves HTTPS. The installer leaves DNS, certificate
issuance and firewall rules to you. Allow the port only from the networks
you intend to use. The local HTTP service stays on loopback.

Open `https://memory.example:8443/ui/` to [pair a browser](access.md#pair-a-browser).
To grant narrower access, [pair an app](#pair-an-app).

If the certificate or socket fails, local access stays available and the
installer reports the failure. Check the service log. Restart the service
after replacing the certificate. Run `xenolith install --no-https` on the
host to stop serving remote clients. To revoke remembered browsers,
use **Sign out all browsers** in Settings before disabling HTTPS.
Use [token revocation](access.md#tokens) to remove an app's grant.

## Pair an app

On a new computer, extract the archive for your OS. Run the included
`xenolith` executable directly (`./xenolith` on macOS and Linux,
`.\xenolith.exe` in PowerShell). Use a stable folder. These steps are for an
app that [the client installer](#install-a-client) doesn't set up.

1. In an authenticated window on the server, open Settings and select `Connect an app`.
2. Run `xenolith remote connect https://memory.example:8443/mcp` on the new
   computer. You can also paste the HTTPS browser address ending in `/ui/`
   or use the server origin. Replace the sample host and port with your own. Check the hostname before entering the code.
3. Choose **Read only** or **Read and save notes**. Both options cover the
   server's own memory. Use the manual workflow for a project or other space.
4. Paste the one-time app code at the prompt. Save the printed token ID for
   `xenolith token revoke <id>` on the server. The code expires in five
   minutes and the resulting grant lasts up to 30 days.
5. Set the app's MCP command to `xenolith remote serve` and its SessionStart
   command to `xenolith remote hook`. Use the full executable path. The
   command refuses to overwrite a profile. Use a dedicated
   `XENOLITH_CONFIG_DIR` for each app and set it in both commands.

## Manual setup and server configuration

Run Xenolith on a trusted machine. Give each client its own grant. The
client needs the `xenolith` executable and curl 7.84 or later. It needs no
local service or copy of the shared context.

For an existing reverse proxy, keep the service on loopback. In a dedicated HTTPS
virtual host with a certificate your clients trust, forward only the exact
MCP path. For example, inside an nginx TLS server block:

```nginx
location = /mcp {
    proxy_set_header Host $proxy_host;
    proxy_set_header Forwarded "";
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_pass http://127.0.0.1:47850/mcp;
}
location / { return 404; }
```

The proxy must replace client-supplied forwarding headers on every request. Keep Authorization and request
bodies out of logs. Set `publicUrl` to `https://memory.example` in the
server's config and restart it. Before issuing a token, check that
`curl -i -X POST https://memory.example/mcp` gets 401 and that
`/api`, `/ui` and `/status` get 404 from the proxy.

For a client that reads and sends notes to an existing project, run
`xenolith grant client:desk ctx:append:project:atlas` on the server.
Use `ctx:read:project:atlas` instead for a reader. Access to the server's
own memory needs an explicit scope such as `ctx:append:machine:local`.

**On the client**, pipe the token from a trusted source. For example, with
SSH access to the server, run the following in a shell:

```sh
ssh memory.example xenolith token create client:desk --days 30 |
  xenolith remote configure https://memory.example/mcp
xenolith remote hook
```

Save the token ID printed on stderr for revocation. The URL and token go
together in an owner-only `remote.json` in Xenolith's config directory.
Use a separate `XENOLITH_CONFIG_DIR` for each profile, set the same way
for configuration, the hook and the app. Any process running as you can
read the token. Keep it out of app settings, shell arguments and Git.

Replace the app's local Xenolith MCP entry with this stdio entry, using
the full executable path if needed:

```json
{ "command": "xenolith", "args": ["remote", "serve"] }
```

Use `xenolith remote hook` for SessionStart. The hook asks for preferences
in the first space the token can read. It sends no event or transcript.
The optional Stop reminder stays local. The installer still sets up local
connections, so check the commands after reinstalling.

Restart the app and call `context_start` to check the space. A failed
connection ends the remote server process. The hook returns a short
reminder instead. Neither reads a local wiki. To rotate, repeat the pipe,
restart the app and run `xenolith token revoke <old-id>` on the server.
To disconnect, revoke the token, remove the entries and delete the profile.
