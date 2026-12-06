# Leonida Discord administrator

Original, dependency-free Node 24 adapter. Player accounts remain Leonida accounts. This bot uses Discord only as an administrator interface. It receives signed HTTP interactions (no Gateway connection, privileged intents or player Discord login), and polls the opt-in local server audit bridge. No service is enabled by adding these files.

## Configuration and activation

Copy `.env.example` to a private `.env`, restrict its filesystem permissions to the server/bot operator, and fill in the values. Generate an unpredictable bridge token, for example `node -e "console.log(require('node:crypto').randomBytes(32).toString('hex'))"`. Give the dedicated bot only View Channel and Send Messages access to a private alert channel. Configure explicit guild/user/role allowlists; guild administrators have no implicit bypass in the adapter. Discord command permissions default to disabled; explicitly grant the selected role access to `/leonida` in the guild integration settings as well as configuring this adapter's allowlist.

The game server reads `DARNER_ADMIN_LISTEN` and `DARNER_ADMIN_TOKEN` from its environment. The adapter reads the same token and `DARNER_ADMIN_PORT`. Keep both on the same host. The bridge refuses nonloopback bind addresses and nonloopback peers. Possession of this token grants the four narrow administration actions; local privileged users and a compromised bot process remain trusted infrastructure. Never expose the bridge through a public proxy.

After separately approving service activation, start the game server with that private environment, then `node --env-file=.env bot.mjs`. Place the interaction listener behind your existing HTTPS reverse proxy with request-size and connection limits, preserving the raw request body and Discord signature headers. Configure the Discord application's interaction URL to `https://YOUR_ADMIN_HOST/interactions`. The listener itself binds only `127.0.0.1`. Register guild-only commands explicitly using `node --env-file=.env bot.mjs --register` (this replaces this application's guild command list). Registration and bot startup contact Discord; neither is performed by tests.

## Commands

For notifications only, set `LEONIDA_DISCORD_PRIVATE_CONFIG` to the path of a restricted private JSON file containing `{"webhookUrl":"YOUR_PRIVATE_DISCORD_WEBHOOK_URL"}` and provide `DARNER_ADMIN_PORT` and `DARNER_ADMIN_TOKEN`. Start the same `bot.mjs`. It reads that file in memory and posts only audit notifications to its configured Discord channel; no bot credentials, guild IDs, HTTP interaction listener or command registration are used. The file must remain outside the repository. This mode cannot execute administrator commands. Delivery errors are redacted; redirects and non-Discord webhook hosts are refused. Do not paste the real webhook URL into source, screenshots, logs or test fixtures. Switching to full commands requires removing this environment variable and supplying the full bot configuration described above.

`/leonida status` lists active player IDs. `/leonida kick target reason` removes that current server connection. `/leonida ban target reason` uses the existing account ban store and launcher revocation. `/leonida unban target` accepts an account ID, not a player ID. IDs stay decimal strings to preserve 64-bit precision. Replies are ephemeral; all output disables mentions. The server captures the target's connection generation before applying moderation and refuses a stale generation. Audit entries identify the Discord operator; the existing account-ban administrator field is console actor zero, not a fabricated Leonida account.

Commands pass guild, application, user/role, payload and signature checks before the bridge can be called. Signatures have a five-minute freshness window. Interaction IDs are deduplicated for ten minutes in a bounded map; administrator commands are rate-limited to one per ten seconds. Moderation is never automatically retried after a network error: check status/audit before repeating. The interaction acknowledgement is deferred immediately; the response arrives after the server operation.

## Security telemetry and limitations

The server audit ring holds 512 events and returns at most 128 at a time; overflow/restarts report an explicit gap. The bot advances the cursor after delivery, reconnects with bounded backoff and obeys Discord rate-limit responses. Outbound work is serialized and bounded at 64 requests. Events are operational notifications, not a durable compliance archive. Restarting the bot replays retained events; ambiguous HTTP delivery may duplicate an alert. Retain the game server's logs for investigation. A flood can exhaust retained history, and HTTP outages can delay alerts.

Record only server decisions: joins/leaves, motion refusals, rejected resource/world requests and explicit administrator actions. Motion refusals are heuristic observations, not proof of cheating: loading, title teleports, server-authorized spawn and network jitter require their existing reset/grace handling. Never automatically permanently ban on these alerts. Inventory/money remain server-owned records; arbitrary client reports cannot grant them. Weapon/entity requests must pass existing server authority checks. This adapter does not implement native weapon scanning, client memory scanning, or claim to detect all client Lua modification. A resource hash mismatch can establish a mismatched resource only; a client assertion can be forged. No client report may label another player a confirmed cheater.

## Offline verification

### Python-only notification host

Hosts with Python 3.12 or later can run `python3 -B webhook.py` using only the standard library. This is the preferred notifications-only deployment when Node is unavailable; the signed slash-command bot still requires Node. Use the same `LEONIDA_DISCORD_PRIVATE_CONFIG`, `DARNER_ADMIN_PORT` and `DARNER_ADMIN_TOKEN` environment variables described above. No packages need installing. The Python process issues only `events` requests to the loopback bridge; it cannot receive administrator commands.

The worker validates the private webhook URL before use, connects directly to `discord.com` with default certificate verification, and never follows redirects or environment proxy settings. Bridge reads have a three-second total deadline. HTTPS operations have ten-second socket timeouts and a 64 KiB response limit. The bounded synchronous sender honors `retry_after`, `Retry-After`, and exhausted bucket reset headers; it retries a rate-limited message at most four times. Each bridge response contains at most 128 events, and complete messages stay below 1900 UTF-16 code units. Failures retain the cursor of the last successful chunk. Instance changes restart the cursor; gaps are reported to stderr. As with the Node adapter, restart replay and ambiguous delivery duplicates are possible, and the 512-event server ring is not durable storage.

`leonida-discord-webhook.service.example` is an uninstalled systemd template. Adapt its unprivileged user and executable location to the host. Its `ProtectHome=true` requires the script and private configuration to live outside home directories, such as `/opt/leonida/discord-admin/webhook.py` and `/etc/leonida/discord-webhook.private.json`. The separate `/etc/leonida/discord-webhook.env` should contain only:

```text
LEONIDA_DISCORD_PRIVATE_CONFIG=/etc/leonida/discord-webhook.private.json
DARNER_ADMIN_PORT=46070
DARNER_ADMIN_TOKEN=REPLACE_WITH_THE_SERVER_BRIDGE_SECRET
```

Restrict the environment and JSON files to the service operator; never commit them. Configure the game's matching loopback listener/token separately. Service installation, enablement and outbound delivery are operational actions, not part of offline testing. Stop the worker with SIGTERM; waits are interruptible, while an in-progress HTTPS operation may take up to its socket timeout.

Run the Python fixture suite with `python3 -B -m unittest -v test_webhook.py`. It uses generated temporary configuration, a real ephemeral loopback socket, and mocked HTTPS transport. It never reads the operator's private file or contacts Discord.

Run `node --test core.test.mjs` from this directory. Tests use generated Ed25519 keys, ephemeral loopback ports and in-memory Discord HTTP fixtures; no token, network connection to Discord, command registration or dependency install is needed. Rust bridge tests belong to `darner-session-server` and must run only under the repository's build gate (all game processes stopped; serial builds). Real Discord delivery and end-to-end live-server moderation require a separately authorized deployment and are not established by offline fixtures.

Protocol references verified against Discord documentation: [interaction signatures, acknowledgement and callbacks](https://docs.discord.com/developers/interactions/receiving-and-responding), [rate-limit headers and retry intervals](https://docs.discord.com/developers/topics/rate-limits), [webhook execution with confirmation and mention suppression](https://docs.discord.com/developers/resources/webhook#execute-webhook).
