# Darner multiplayer server

Private. The dedicated co-op server (`darner-server`) and every rule it decides:
cast, progress, session tokens, motion checks and interest range.
The game client only speaks the protocol; it holds none of these rules.

- `crates/darner-session-server`: the server and its rules.
- `crates/darner-session`: the message format (protocol 5) and the client `Connection`.
  A copy of the crate in the game client; it holds no server rules. When the protocol
  changes, update it here and in the client together.
- `docs/coop-server-authority.md`: the design and every server rule.

## Build and run

```
cargo build --release
cargo test
target/release/darner-server serve --mode story --listen 127.0.0.1:46060 --capacity 2
```

Clients connect with `DARNER_COOP_SERVER=<host:port>`, `DARNER_COOP_ROLE=host|guest`,
`DARNER_COOP_NAME`, and `DARNER_COOP_HOST_KEY` / `DARNER_COOP_GUEST_KEY`.

Licensed GPL-3.0-or-later.
