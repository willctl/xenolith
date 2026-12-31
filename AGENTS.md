# Working on Xenolith

Run commands at the repository root. Document current behavior here. Keep
plans outside the repository and release notes on annotated Git tags.
Keep application, UI and installer tests here. Shared crate tests belong
in XenoLib and the cross-app integration suite belongs in XenoNet.
Use Conventional Commits with a plain subject and a body explaining why.
Use Will's established author and committer identity and omit trailers.
Check for concurrent changes before editing or pushing. Never stash or
discard another contributor's work. Write public copy in plain language
and verify claims against the implementation.

- Keep examples and fixtures synthetic. Use an isolated `XENOLITH_HOME` and
  `XENOLITH_DIR` for tests. Keep credentials, host details and real memory out
  of Git, screenshots and test output.
- Keep Xenolith independent. When XenoNet can use the same code, consider
  putting it in XenoLib. Import shared crates from the pinned revision.
  Keep networking dependencies in `net` and `service`. Preserve the
  [Markdown format](FORMAT.md) and the installed hook commands.
- Treat library files and model output as untrusted. Preserve authentication,
  space permissions, approval checks and the private file protections in
  [SECURITY.md](SECURITY.md).

## Choose the checks for your change

| Changing | Read or run |
| --- | --- |
| Rust | Run `bash scripts/check-rust.sh` before pushing. |
| Browser or tray window | Run the [Wasm checks](docs/development.md#build-and-check) in `ui/` and `npm run build` here. |
| Commands, hooks or installer | Build the binaries and run the relevant [behavior tests](docs/development.md#build-and-check). |
| Storage, access, sync or curator | Check the [invariants and their tests](docs/invariants.md) for the affected code. |
| Shared dependencies | Follow the [lockfile procedure](docs/development.md#shared-rust-dependencies). |
| Release | Follow the [release checklist](docs/development.md#releases). |

Run `node scripts/check-public.mjs --staged` before publishing. Commit only
your own changes. Keep release files immutable.
