# romevi-server: notes for Claude Code

@AGENTS.md

AGENTS.md above is the whole guide. In short:

- Before you say it works: `cargo fmt --all`, clippy with `-D warnings`, `cargo test --workspace
  --locked`, `cargo run -p romevi-api --locked -- --check`, and the four Python checks
  (`check-licenses.py`, `check-layers.py`, `check-sizes.py`, `check-packaging.py`, `pins.py --check`). Report the real
  result lines.
- Code goes where `docs/design/ARCHITECTURE.md` puts it; the layer and size lists only shrink.
- API, setting or guide changes are documented in `docs/site/` and the reference in the same work.
- Commit what you change; push only when the owner asks (a push to `main` can publish a release).
- Never read `secrets.toml` files with real keys, account files or other secrets.
