# Developing Xenolith

Run commands from the repository root unless a step names another directory.
Install Node.js 20 or later and Rust through rustup, then run `npm ci`.
See [implementation rules and tests](invariants.md) for the checks that cover each feature.

For history before the split, see the [original source](https://github.com/willctl/xenonet/tree/07242657f4d104361089b70d3610b86949c68cc4/xenolith).

## Where things are

- `rust/`: the programs that ship, in their own workspace and `Cargo.lock`. `crates/core`
  (xenolith-core: the folder, curator, held changes, search, spaces and their chains, the
  upgrade from 1.x, grants and access, on xenolib-id, -log, -authz and -harness), `crates/mcp`
  (xenolith-mcp: the MCP server's tools, resources and prompts), `crates/cli` (`xenolith`: the
  stdio server, the session hook, the commands and the installer, on the core alone, since the hook starts it for every conversation), `crates/service`
  (`xenolith-service`: the HTTP service, the window API, the curator and the Windows service),
  `crates/net` (xenolith-net: Xenolith between machines on xenolib-net, `xenolith/sync/2` and
  `xenolith/join/1` on its own endpoint, and sync/2 over XenoNet's forward in shared mode
  (`shared.rs`), so iroh and tokio; only the service takes it; what sync keeps in
  `<state>/sync/` and what its entries do to the folder are the core's `sync.rs`, what it holds of
  XenoNet (the grant, the chains, binding a peer to its machine) the core's `xenonet.rs`) and `crates/tray` (`xenolith-tray`). Nothing but xenolith-net and the
  service may reach tokio, reqwest, rustls or iroh (`scripts/light.mjs`).
- `ui/`: the shared browser and tray window. Rust compiles to Wasm, and wgpu renders the
  crystal on WebGPU with an SVG fallback. `npm run build` places it in `dist/runtime/ui`.
- `test/*.mjs`: the behaviour suites, run against the Rust programs. `eval/` and `scripts/eval.mjs`:
  the memory eval. `protocol/PROTOCOL.md`: what every connected app is told to do. `FORMAT.md`:
  the folder's format, for programs that read it (XenoNet among them).
- `scripts/`: the window's build, the icons, the release payload and archives (`package.mjs`,
  `archive.mjs`, `verify-archive.mjs`, `release-draft.mjs`), `install-local`, `ui:preview`, the
  eval and the bench. `scripts/lib.mjs` and `scripts/paths.mjs` hold what the
  scripts and tests need of an installed Xenolith.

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

A release is a tag `xenolith-v<version>` and four archives, built by
`.github/workflows/xenolith-release.yml`. Each archive holds one folder, `xenolith-<version>-<target>/`
(targets darwin-arm64, darwin-x64, linux-x64, win32-x64), that `xenolith install` installs from.

1. Set the version in `package.json` and `rust/Cargo.toml`, then run `npm install` (the lock file)
   and `cargo build` in `rust/` (Cargo.lock). Behaviour changes raise the minor version.
2. Write `docs/releases/<version>.md`: what changed for a person, what they must do, and how to
   install from the archive on each OS. Use plain language and include the steps you tested.
3. `node scripts/release-draft.mjs --check` checks the versions and the notes.
   `node scripts/package.mjs --target <this machine> --verify` builds this machine's archive into
   `dist/release` and installs it into a fake home (`scripts/verify-archive.mjs`).
4. Push the tag (`git tag -a xenolith-v1.9.0 -m "Xenolith 1.9.0"`). The workflow runs the checks,
   builds and verifies the archives, and makes a draft release "Xenolith <version>" with the
   archives, `SHA256SUMS` and the notes. It never publishes. Run by hand, it uploads the archives
   as workflow artifacts and makes no release.
5. Test the archives and publish the draft. Leave existing release files intact.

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
