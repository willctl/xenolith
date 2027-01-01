# Developing Xenolith

Run commands from the repository root unless a step names another directory.
Install Node.js 20 or later and Rust through rustup, then run `npm ci`.
See [implementation rules and tests](invariants.md) for the checks that cover each feature.

## Where things are

| Path | What to change here |
| --- | --- |
| [core](../rust/crates/core) | Markdown files, search, filing, approvals, grants and space history |
| [mcp](../rust/crates/mcp) | Tools, resources and prompts |
| [cli](../rust/crates/cli) | The `xenolith` command, stdio server, hooks and installer |
| [service](../rust/crates/service) | HTTP, the window API, curator process and Windows service |
| [net](../rust/crates/net) | Peer connections, joining and sync over XenoNet |
| [tray](../rust/crates/tray) | Tray and menu bar controls |
| [ui](../ui) | Rust and WebAssembly window shared by the browser and tray |
| [test](../test) and [eval](../eval) | Behavior tests and [memory evaluations](memory-eval.md) |
| [scripts](../scripts) | Build, packaging, archive verification, previews and benchmarks |

Keep network dependencies in `net` and `service`. [The dependency check](../scripts/light.mjs)
keeps them out of the CLI and other crates. The core owns sync state and
file changes. The network crate handles `xenolith/sync/2` and `xenolith/join/1`.

The [window dispatcher](../rust/crates/service/src/uiapi.rs) checks access before
calling an operation. The [MCP dispatcher](../rust/crates/mcp/src/mcp.rs) selects
and authorizes a single space per call. Keep these checks in the dispatchers.
The window and core compile the same [edit states](../rust/crates/core/src/edit_state.rs)
without bringing storage or networking into Wasm.

[Client protocol](../protocol/PROTOCOL.md) · [File format](../FORMAT.md)

## Build and check

- In `ui/`, run `rustup target add wasm32-unknown-unknown` and
  `cargo install --locked wasm-bindgen-cli --version 0.2.130` once. The CLI version must
  match wasm-bindgen in `ui/Cargo.lock`. Run `cargo fmt --check`,
  `cargo clippy --target wasm32-unknown-unknown --locked -- -D warnings` and
  `cargo test --locked` there when changing the window.
- `npm run build`: the window, and a check that `package.json` and `rust/Cargo.toml` agree on the
  version.
- `scripts/check-rust.sh` (Linux, WSL or macOS): rustfmt, clippy for this OS and Windows (on a
  Mac, macOS), and the Rust unit tests. Run it before pushing Rust changes. On Windows without
  cargo, run it in WSL. The Windows lint needs MinGW-w64's gcc: XenoLib builds C.
- `npm test` (or `node --test test/<suite>.mjs`): the suites against the Rust programs in
  `rust/target/release`, else `rust/target/debug` (or `XENOLITH_RUST_BIN`, with `xenolith-service`
  beside it or at `XENOLITH_SERVICE_BIN`). Build them first: `cargo build --release --workspace`
  in `rust/` (the tray and installer suites need `xenolith-tray` too).
- To see a change end to end, run an isolated instance: `npm run ui:preview` (a snapshot copy of
  your shared context folder on port 47859), or `xenolith-service serve --http --port 0` with
  `XENOLITH_HOME` and `XENOLITH_DIR` set to temp folders.
- `rust/rust-toolchain.toml` pins the Rust that builds everything, here and in CI. `cargo build`
  in `rust/` builds everything but the tray; `--workspace` adds the tray, which on Linux needs
  `libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev`.
- CI runs the Rust checks and behavior suites on Linux, Windows and macOS.
  The dependency job checks both Rust workspaces against `deny.toml`.

## Dependency checks

Run `npm audit --package-lock-only --include=dev` to check the JavaScript
dependencies used in tests and evaluations. The installed Rust programs
do not need the Node SDK.

The Linux tray uses GTK 3, which requires glib 0.18. The Rust workspace
pins a [backport](https://github.com/gtk-rs/gtk-rs-core/pull/2009) of the
[iterator fix](https://github.com/gtk-rs/gtk-rs-core/pull/1343). It has
the same version number as the affected release. Run `node scripts/xenolith-lock.mjs`
to check the resolved Git revision of glib and its bindings.

## Shared Rust dependencies

[XenoLib](https://github.com/willctl/xenolib) owns the shared crates and their
schema, protocol and compatibility tests. Cargo fetches the commit pinned in
`rust/Cargo.toml`. No sibling checkout is required.

1. Update every XenoLib `rev` in that manifest to the same full commit ID.
2. In `rust/`, run `cargo tree --workspace` to resolve the new revision.
3. From here, run `node scripts/xenolith-lock.mjs`. Use `--fix` to align registry
   versions with the library, then review the lockfile diff and run the tests.
4. Run `cargo deny --manifest-path rust/Cargo.toml --config deny.toml --locked check`.
   Commit the manifest and lockfile together.

## Install a local build

Run `npm ci` and `npm run install-local` from the repository root. Pass installer options after `--`. Run `npm run uninstall-local` to remove the integration.

## Releases

1. Set the version in `package.json` and `rust/Cargo.toml`. Refresh the locks
   with `npm install` and `cargo build` inside the respective workspaces.
2. Run `node scripts/release-draft.mjs --check` and
   `node scripts/package.mjs --target <target> --verify`. The archive
   check uses an isolated home.
3. Write the release notes in an annotated tag, `xenolith-v<version>`.
   Describe the user-visible changes, supported platforms and any required
   action. Push the tag after reviewing the notes and the commit.
4. The [release workflow](../.github/workflows/xenolith-release.yml) builds
   and verifies the archives. It creates a draft with the tag notes and
   `SHA256SUMS`. A manual workflow run produces artifacts only.
5. Test the downloads and review the draft before publishing. Leave
   published tags and assets intact.

## With XenoNet (optional)

Xenolith runs independently. If you also use [XenoNet](https://github.com/willctl/xenonet),
the two applications work together in two ways.

- **It shows the shared context.** XenoNet's map reads the folder (pages, the
  log and the inbox, as [FORMAT.md](../FORMAT.md) describes them) and shows each
  session's writes next to the pages they touch. It only reads; Xenolith's
  server does all the writing.
- **It can carry sync between machines.** With a grant from XenoNet, Xenolith
  syncs over XenoNet's endpoint with the members of its networks
  ([shared mode](sync.md#sync-between-machines)). XenoNet terminates QUIC, so it
  reads what it carries: the same account, which reads the folder anyway.
  Xenolith decides again on its own copies of the chains and each peer's
  signed hello.

## Design notes

- Locks use `mkdir .locks/<name>.lock`, the same mutex v1.1 used, so old and new
  servers exclude each other during an upgrade. An `owner` file holds the pid,
  the process start time and a token. Every process also holds
  `.locks/alive/<pid>-<start>.alive` open with share mode 0 for its lifetime.
  Windows closes that file the moment the process dies, so any process, under
  any account, can detect a dead owner and break its lock at once. Another
  process breaks a live owner's lock only after 5 minutes.
- Every write goes to a temp file, then fsync, then rename, with LF line endings
  only. Readers never see a partial file. The server acknowledges a note only
  after it is fsync'd.
- The plugin points at a stable runtime outside the apps' plugin caches, with
  absolute paths written at install time. The hook command uses an 8.3 short
  path when the program's path has spaces, so it runs identically under bash,
  cmd and PowerShell.
- The HTTP server is a small purpose-built HTTP/1.1 server: a thread per
  connection (at most 128), whole request bodies read up front with a 4 MiB
  cap, strict parsing (no line folding, no Content-Length with
  Transfer-Encoding, exactly one Host), and one write per response.
- Windows opens files slowly, because each open is scanned. So the server keeps
  the request log open and caches read-only views of pages, log days and notes,
  keyed by their directory listing's size and time. The release build optimizes
  for size, because launching a larger program costs a longer scan.
