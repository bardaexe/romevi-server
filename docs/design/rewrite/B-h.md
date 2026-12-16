# B-h Voice: specification

Package **B-h** of phase B (`licensing/PLAN.md`, section 7). The owner decided that **the voice
crate is written anew from our own design**: `crates/romevi-voice/` is removed whole and this
document is the requirements and interface specification for the new crate (sections 1 to 4
and 6). The server's voice files are removed per item and rebuilt from section 5; where only the
server uses something, its design is free as long as the wire behaviour of section 2 holds.

Tree: branch `rewrite-b`. Stub comments read `todo!("B-h §<section> <item>")`.

## 0. Overview

### 0.1 Files

| File | What happens |
|---|---|
| `crates/romevi-voice/**` (19 files: `Cargo.toml`, `examples/speech_sample.rs`, `src/lib.rs`, `client.rs`, `codec.rs`, `control.rs`, `device.rs`, `packet.rs`, `speech.rs`, `speech.ps1`, `speech/asr.py`, `speech/asr.rs`, `speech/rvc.rs`, `speech/wave.rs`, `speech/zero_shot.rs`, `worker.rs`, `worker/capture.rs`, `worker/conversation.rs`, `worker/playback.rs`) | Removed whole; a stub crate stands in until the new one is written |
| `crates/romevi-server/src/voice.rs` | Items removed: `Server::set_voice`, `Shared::set_voice_radius`, `Shared::serve_voice`, `Shared::voice_identity`; `Shared::voice_radius` stays |
| `crates/romevi-server/src/voice/relay.rs` | Everything removed: `Presence`, `State`, `Relay` and its methods (`new`, `radius`, `set_radius`, `update`, `answer`), `near`, the four bounds constants |
| `crates/romevi-server/src/voice/relay/tests.rs` | Removed whole; rewrite from §7 |

### 0.2 Items removed (one line each)

- crate `romevi-voice`: everything (the public modules `client`, `codec`, `control`, `packet`,
  `speech`, `worker`; the private `device`; the constants; `VoiceError`; the example; the two
  scripts; the crate's eight tests).
- `voice.rs`: `impl Server :: fn set_voice` (§5.1), `impl Shared :: fn set_voice_radius` (§5.2),
  `impl Shared :: fn serve_voice` (§5.3), `impl Shared :: fn voice_identity` (§5.4).
- `voice/relay.rs`: `struct Presence` (§5.5), `struct Relay` with `new`, `radius`, `set_radius`,
  `update`, `answer` (§5.6), its per-player state, the distance test and the bounds (§5.6).
- `voice/relay/tests.rs`: four tests and their helper (§7.3).

### 0.3 Names and signatures that must stay

Callers outside the removed set use exactly these; keep them (or change the caller in the same
work and say so):

| Name | Signature / shape | Used by |
|---|---|---|
| `romevi_voice::VoiceError` | public enum, `Debug` + `Display` + `std::error::Error`; variants at least `Authentication` and `Position` (unit variants, matched by name) | `stream_tests.rs`, server relay |
| `romevi_voice::client::Client<S>` | public struct with public field `player: u64` | `stream_tests.rs`, `quic_tests.rs` |
| `Client::attach_over` | `pub fn attach_over(stream: S, version: &str) -> Result<Client<S>, VoiceError>` for any `S: Read + Write` (must accept `romevi_session::memory::Pipe` and `romevi_quic::Stream`) | both tests |
| `Client::exchange` | `pub fn exchange(&mut self, packet: Option<&Packet>) -> Result<Vec<Received>, VoiceError>` (called with `None`) | both tests |
| `romevi_voice::packet::{Packet, Received, parse_reply}` | §3.3 | the rewritten relay tests (and the relay, if the writer has it reuse the crate's packet rules, which is recommended) |
| `Server::set_voice` | `pub fn set_voice(&self, radius: f32) -> anyhow::Result<()>` | `bin/romevi-server.rs:219`, `stream_tests.rs:198`, `quic_tests.rs:57` |
| `Shared::set_voice_radius` | `pub(crate) fn set_voice_radius(&self, radius: f32) -> anyhow::Result<()>` | `console.rs:1357` |
| `Shared::serve_voice` | `pub(super) fn serve_voice<S: Duplex>(&self, wire: Wire<S>, hello: &str, link: &Link) -> Result<(), Error>` | `lib.rs:821` |
| `voice::Relay` | a type reachable from the crate root as `voice::Relay`, held in `Shared::voice: OnceLock<Mutex<voice::Relay>>` | `lib.rs:217`, `lib.rs:328` |
| `Relay::radius` | `pub fn radius(&self) -> f32` (the current radius in metres) | kept `Shared::voice_radius` (`voice.rs:26-30`) |

### 0.4 Surrounding code the writer must know

- **Streams.** A game reaches the server over one QUIC connection; each conversation is a
  stream whose first line says what it is. `Shared::serve_wire` (`lib.rs:796`) reads that first
  line (`Wire::read`, which allows 5 seconds) and `serve_stream` hands a line whose first word is
  `VOICEJOIN` to `serve_voice` with the wire, the line and the connection's `Link`. Frames are
  newline-terminated ASCII lines of at most `romevi_session::FRAME_LIMIT` (8192) bytes
  (`romevi_session::wire`). `Wire::read_next` waits for the next frame without a time limit and
  fails with an `Io` error of kind `UnexpectedEof` when the other side ends the stream.
- **Seats.** `Link::seat()` gives the `(PlayerId, connection number)` the connection holds, if
  any. In the lobby, `seats[id]` has `connection` (the number of the connection holding it),
  `left` (set while the seat waits for its player to come back), `loaded` (the world epoch the
  player's game last reported in free roam), `launcher` (the lease) and `profile`;
  `lobby.players[id].motion?.transform?` is the last accepted pose (`.position()` gives
  `[f32; 3]`); `lobby.world_epoch` is the current world; `lobby.entities.routing.bucket_of(id)`
  is the player's routing bucket (`docs/site/developers/routing-buckets.md`: voice carries only
  within a bucket). `Shared::require_launcher` says whether a valid launcher lease is required;
  `Shared::launchers.valid(lease, profile)` checks one. `Shared::acts_for` (`lib.rs` around
  1450) already does the seat and lease checks for a `Requester`; the writer may use it.
- **Error words.** `romevi_session::Error::code()` gives the word after `ERROR`: `frame` (bad
  frame), `version`, `key`, `launcher`, and others. `romevi_session::VERSION` is `"18"`.
- **Settings.** `set voice_radius <m>` in `server.cfg` is parsed and range-checked (1 to 100) by
  `config/values.rs` into `Settings::voice_radius`; the program calls `Server::set_voice` with it
  at start. The console (`console.rs`) shows and changes it live through `Shared::voice_radius`
  and `Shared::set_voice_radius` (owner's code, stays).

## 1. Who uses the crate today

Searched: the whole workspace (`crates/`, `docs/`, `README.md`, `server.cfg.example`,
`.github/`), the launcher (`romevi-client/src-tauri` and `romevi-client/src`), the runtime
repository `romevi-client-artifacts` and the portal.

| Where | What it uses |
|---|---|
| `crates/romevi-server/Cargo.toml:30` | depends on `romevi-voice` |
| `crates/romevi-server/src/voice/relay.rs` | `VoiceError` (variants `Position`, `Frame`, `Rate`, `Sequence`), `packet::Packet` (`parse`, `sequence`, `encoded`), `packet::Received` (`speaker`, `packet`) |
| `crates/romevi-server/src/voice.rs:110` | `VoiceError::Position` (turned into `ERROR voice-position`) |
| `crates/romevi-server/src/voice/relay/tests.rs` | `packet::parse_reply` |
| `crates/romevi-server/src/stream_tests.rs:196` `voice_attaches_over_any_stream` | `client::Client::attach_over`, `.player`, `.exchange(None)`, `VoiceError::Authentication`, `VoiceError::Position` |
| `crates/romevi-server/src/quic_tests.rs:55` `a_game_joins_asks_listens_moves_talks_and_is_looked_at_over_quic` | `client::Client::attach_over` over `Connection::open_stream()`, `.player`, `.exchange(None)` |
| `crates/romevi-client/src/settings.rs` (the in-game framework DLL) | does **not** link the crate. At attach it sets environment variables for it: the switches `ROMEVI_PROXIMITY_VOICE` and `ROMEVI_COMPANION_VOICE` (default `1` unless the launcher set `0` or `1`), and the six local speech settings of `VOICE` read from `client-settings.json` (§4.7) |
| `crates/romevi-client/src/attach.rs:102-119` | reads `client-settings.json` from `ROMEVI_HOME`, logs `ignoring local voice settings: …` on a bad file, and puts the resolved values into the process environment |
| docs | `docs/HOSTING.md` (852, 884-886, 910, 919, 1459), `docs/site/owners/server-cfg.md` (75, 93, 97, 397), `console.md` (42, 49), `troubleshooting.md` (86), `updating.md` (35: voice speaks protocol 18), `routing-buckets.md` (161), `docs/framework/README.md` (64), `docs/framework/SECURITY.md` (324: voice is not covered), `server.cfg.example` (30-31) |

**Not used by anyone today:** the game-side part of the crate (`worker::start`, `control::*`,
`codec`, devices, companion speech). No crate in the workspace calls them, the framework DLL
does not depend on the crate, and neither the launcher nor the runtime repository names voice,
`VOICEJOIN` or any of the variables. Nothing reads `ROMEVI_PROXIMITY_VOICE` or
`ROMEVI_COMPANION_VOICE` today. The new crate must still provide the game side (section 4) so
the framework can start it later; its exact Rust API is the writer's (section 4.6 gives the
operations it must offer).

## 2. Wire protocol (protocol 18)

Everything in this section is an interface: any client and the server must keep it exactly.

### 2.1 The voice stream

1. The game opens a new stream on its existing connection (the one whose control stream holds
   its seat) and writes one line: `VOICEJOIN <version>`, where `<version>` is the session
   protocol version (`18`). Exactly two space-separated fields.
2. The server answers one line:

| Server line | When | Client error (§3.2) |
|---|---|---|
| `VOICEJOINED <id>` | Accepted. `<id>` is the seat's player id, decimal, never 0 | none |
| `ERROR version` | Second field is not the server's protocol version | `Protocol` |
| `ERROR frame` | Malformed hello (wrong word, missing version, extra fields) | `Protocol` |
| `ERROR key` | The connection holds no seat, or the seat is no longer held by this connection, or it is waiting for its player to come back | `Authentication` |
| `ERROR voice-off` | The hello is valid and the seat held, but the server has no voice (`voice_radius` unset) | `Authentication` |
| any other `ERROR <word>` | (not sent today) | `Authentication` |
| anything else | | `Protocol` |

   The seat checks come before the voice-off check: an invalid hello or seat is reported even
   when voice is off. After any `ERROR` line the server ends the stream.
3. After `VOICEJOINED`, the conversation is strictly request then reply, one line each, the
   client always speaking first:

| Client line | Meaning |
|---|---|
| `VOICES` | Poll: send me what is waiting for me |
| `VOICE <sequence> <data>` | One packet of my speech (§2.2), and send me what is waiting for me |

| Server line | Meaning |
|---|---|
| `VOICES <n>` followed by `n` entries ` <speaker>:<sequence>:<data>` | Up to 4 packets for this listener, oldest first; `VOICES 0` when nothing waits |
| `ERROR voice-position` | The requester has no usable world position now (not in the world, not loaded in the current world epoch, no accepted pose yet, or not among the players the relay tracks). **The stream stays open**; the client keeps polling |
| `ERROR voice` | The request was refused: malformed request, rate exceeded, or a replayed or stale sequence (§2.3). The stream stays open |
| `ERROR key` | The seat is no longer this connection's (resumed elsewhere, or waiting for its player). The server ends the stream after this line |
| `ERROR launcher` | Launcher leases are required and the seat's lease is no longer valid. The server ends the stream after this line |

   Entries are separated by single spaces: `VOICES 2 7:15:AQID 9:301:BAUG`. The speaker is the
   sending player's id (decimal u64, never 0); the client never claims an identity, the server
   adds it.

4. The stream ends when the client closes it; the server then ends its side quietly (§5.3).

### 2.2 The voice packet

| Part | Form | Bounds |
|---|---|---|
| sequence | decimal unsigned 32-bit integer | 0 to 4294967295 |
| data | standard base64 (alphabet `A-Z a-z 0-9 + /`, with `=` padding) of the Opus packet bytes | at most 1700 characters (base64 of 1275 bytes); decodes to 1 to 1275 bytes |
| audio | exactly one Opus frame: 40 ms of 48 kHz mono, that is 1920 samples | `MAX_PACKET` = 1275 bytes, the Opus limit for one frame |

A packet with empty audio, more than 1275 bytes, a sequence that is not a u32, or data that is
not valid base64 is malformed.

Line bounds:

| Line | Limit |
|---|---|
| any line, either way | 8192 bytes plus the newline, ASCII only (the session frame limit) |
| a client request at the relay | 2048 bytes (a `VOICE` line is at most about 1720) |
| a reply the client accepts | 8192 bytes, `n` at most 4, exactly `n` entries |

### 2.3 Sequence numbers and replay

- The sender numbers its packets 0, 1, 2, … per voice channel, one per captured 40 ms frame,
  wrapping from 4294967295 to 0. A number is used up even when the frame could not be sent.
- **Newer** means serial-number order on 32 bits: `b` is newer than `a` when `(b − a) mod 2^32`
  is between 1 and 2^31 − 1. Equal, or a difference of 2^31 or more, is not newer.
- The relay accepts a speaker's packet only if it is newer than that speaker's last accepted
  one (the first packet is always accepted, and after a reset of the speaker's state, §5.6);
  otherwise `ERROR voice`.
- A receiving client applies the same rule per speaker and silently drops a packet that is not
  newer.

### 2.4 Codec parameters

| Parameter | Value |
|---|---|
| Codec | Opus, application "VoIP" |
| Sample rate | 48,000 Hz (`SAMPLE_RATE`) |
| Channels | 1 (mono) on the wire; playback is stereo after panning |
| Frame | 40 ms = 1920 samples (`FRAME_SAMPLES`, `FRAME_MS`) |
| Packet | one frame, at most 1275 bytes |
| Bitrate | not fixed by the protocol: the encoder's default variable rate (the `opus-pure` 0.2.6 default target is 64 kbit/s); the writer may set a voice-appropriate rate, since every Opus decoder reads any rate |
| Capture format | 16-bit signed PCM samples |
| Decoded format | 32-bit float samples in −1 to 1 |

A decoder must reject a packet that does not decode to exactly 1920 samples.

## 3. The crate's public interface

### 3.1 `VoiceError`

One public error enum for the crate, `Debug`, `Display` and `std::error::Error`, convertible
from `std::io::Error`. Variants by meaning (names marked * are used by name outside the crate
and must keep that name; the rest the writer may name, merge or extend):

| Variant | Meaning |
|---|---|
| `Frame` | A malformed or out-of-bounds line, packet, sample buffer, wave file or script output |
| `Position`* | The server answered `ERROR voice-position`; or (server side) the speaker has no usable position; or a radius outside 1 to 100 m |
| `Rate` | More than the allowed packets per second (§5.6) |
| `Sequence` | A replayed or stale sequence (§2.3) |
| `Protocol` | The other side speaks another version or does not speak this protocol: `ERROR version`, `ERROR frame`, an unknown reply word, `ERROR voice`, or a bad local version string |
| `Authentication`* | The server refused the seat (`ERROR key`, `ERROR launcher`, `ERROR voice-off`, any other `ERROR` word to the hello) |
| device error with a code | An audio device call failed; carries the system's error code |
| codec error with text | The Opus encoder or decoder failed |
| speech error with text | Companion speech failed (§6) or voice could not start |
| `Io` | An I/O error of the stream or a file |

Display texts are not read by any program; the writer words them.

### 3.2 `client::Client`: the voice channel over a stream

`Client<S>` runs the protocol of §2.1 over any byte stream `S: Read + Write` that already
reaches the server (a new stream of the game's connection). It sets no timeouts of its own: how
long a read or write may wait is the stream's.

**`Client::attach_over(stream, version)`**
- `version` must be 1 to 8 ASCII digits; otherwise return `Protocol` at once, **without
  writing or reading anything** (a test passes a stream nobody answers).
- Write `VOICEJOIN <version>`, read one reply line, map it as in the table of §2.1.
- On `VOICEJOINED <id>`: `<id>` must be present, a decimal u64, not 0, with nothing after it;
  otherwise `Frame`. Return the client with `player` set to `<id>`.

**`Client::player`**: public `u64`, the seat's player id the server gave.

**`Client::exchange(packet)`**: send `VOICES` when `packet` is `None`, else `VOICE <sequence>
<data>` for the packet; read one reply line and parse it with `packet::parse_reply`. Returns
the received packets (possibly empty), or `Position` for `ERROR voice-position` (the channel
remains usable: the next call works normally), or another error.

**Line rules on the client:** a line it writes must be at most 8192 bytes with no CR or LF
(else `Frame`); a line it reads must end with LF within 8193 bytes, may have one CR before the
LF (dropped), and must be ASCII (else `Frame`); a stream that ends before the LF gives `Frame`
or `Io`.

### 3.3 `packet`

**`Packet`**: one encoded frame and its sequence. Constructed from `(sequence: u32, bytes)`
with bytes 1 to 1275 long (else `Frame`); read back as `sequence()` and the bytes; `parse(sequence
text, base64 text)` builds one from wire text with the bounds of §2.2 (base64 text longer than
1700 characters is refused before decoding); `encoded()` gives the base64 text; the request
line form is `VOICE <sequence> <base64>`. Equality compares sequence and bytes.

**`Received`**: `{ speaker: u64, packet: Packet }`, public fields (the server builds it; tests
compare it).

**`parse_reply(line) -> Result<Vec<Received>, VoiceError>`**:

| Input | Result |
|---|---|
| longer than 8192 bytes | `Frame` |
| exactly `ERROR voice-position` | `Position` |
| any other first word than `VOICES` (including other `ERROR` lines) | `Protocol` |
| `VOICES` with no count, a count that is not a number, or a count above 4 | `Frame` |
| an entry not of the form `<speaker>:<sequence>:<data>` (exactly three parts), a speaker that is not a u64 or is 0, a bad packet | `Frame` |
| more or fewer entries than the count | `Frame` |
| otherwise | the entries in order |

Fields are separated by whitespace.

### 3.4 `codec`

**Encoder**: Opus, 48 kHz, mono, VoIP. Encodes exactly 1920 16-bit samples (else `Frame`)
with a given sequence into a `Packet`. Encoder failures give the codec error.

**Decoder**: Opus, 48 kHz, mono. Decodes one `Packet` into exactly 1920 float samples (else
`Frame`). One decoder per speaker (Opus decoders keep state).

**Spatial gains** `gains((listener position, listener heading), speaker position, radius) -> [left, right]`:

| Rule | Value |
|---|---|
| Any coordinate, the heading or the radius not finite, or radius ≤ 0 | `[0, 0]` |
| Distance `d` | Euclidean, in 3 dimensions, metres |
| Volume | `1 − d / radius`, clamped to 0 to 1: full at the listener, silent at and beyond the radius |
| Side `s` | the component of the direction to the speaker along the listener's right-hand axis, divided by `d`, clamped to −1 to 1; 0 when `d` ≤ 0.01 m. Heading `h` in radians; the right-hand axis in the horizontal plane is `(−sin h, cos h)`: at heading 0 a speaker at +y is on the right, at −y on the left |
| Left gain | `volume × sqrt((1 − s) / 2)` |
| Right gain | `volume × sqrt((1 + s) / 2)` (constant power: left² + right² = volume²) |

### 3.5 Constants

Public: `SAMPLE_RATE` = 48000, `FRAME_SAMPLES` = 1920, `FRAME_MS` = 40, `MAX_PACKET` = 1275,
`DEFAULT_RADIUS` = 30.0 (metres, the client's own fade radius, §4.5). The writer may add more.

## 4. Required behaviour of the game side

The game side is a set of background workers driven by a small shared state that game threads
read and write without waiting on audio or network. **The game's own threads (render, input,
script) must never block** on a device, the network or a speech process; every queue between
workers is bounded and drops instead of waiting. Threads, modules and types are the writer's.

### 4.1 Shared state and push to talk

The state holds: whether voice is enabled; whether push to talk is held; the current scene
(listener position and heading, and a map from speaker id to position) with the time it was
last set; the companion id (§6); a pending companion reply text (§6); the current lip-sync
record (§6); and a status for display.

**Status** (a snapshot the game reads): `enabled`, `transmitting`, `held`, `capture` (one of
idle, opening, recording with a level 0 to 100, unavailable), and a human-readable `message`.
Initial: all false, idle, a message saying voice is off.

Operations the game calls (names are the writer's):

| Operation | Effect |
|---|---|
| set push to talk (held: bool) | A press (from not held) sets capture to opening. Release sets transmitting false and capture idle. `held` mirrors into the status |
| update scene (scene) | Stores the scene with the current time |
| clear scene | Forgets the scene. **Does not touch push to talk, transmitting or capture**: losing the position must not release a held microphone |
| set / get companion id | |
| status | Snapshot of the status |
| lip sync | Snapshot of the current lip-sync record, if any |
| speak reply (text) | Stores text for the companion to say (§6): only if at most 512 bytes and not blank; a newer one replaces an unsent one |

A scene is **fresh** while it was set less than 2 seconds ago. Workers treat a stale scene as
no scene.

While a frame is captured and push to talk is held and voice enabled, `capture` shows
recording with level = peak absolute sample × 100 / 32768, capped at 100, and `transmitting`
is true.

### 4.2 Devices

| | Capture | Playback |
|---|---|---|
| Device | the system's default input | the system's default output |
| Format | 48 kHz, mono, 16-bit signed PCM | 48 kHz, stereo interleaved, 32-bit float |
| Unit | one 40 ms frame (1920 samples) per call; fewer is an error (`Frame`) | one 40 ms frame (2 × 1920 values) per call; another length is `Frame` |
| Wait | at most 500 ms for the device; longer is a device error | at most 500 ms for the frame to be played |

Opened only when needed (capture on a push-to-talk press, playback when something is audible)
and closed when not. Device failures carry the system code. On Windows the device API is the
writer's choice (the old one was WinMM with event completion). If the device cannot return a
buffer it was given, never free memory the device may still write. Other platforms: starting
voice returns a speech/start error saying Windows audio is required (the writer may add
platforms).

### 4.3 Capture

- Runs only while push to talk is held and voice is enabled; otherwise the microphone is closed
  and the worker idles (checking about every 10 ms).
- Each captured frame: if push to talk was released meanwhile, discard it; else mark
  transmitting, encode it with the next sequence (§2.3), and offer `(capture time, packet)` to
  the network worker through a queue of **4**; drop it if the queue is full (stale real-time
  audio is never waited for).
- A device that cannot open, a capture failure, or an encoder failure: report it in the status
  message, close the device, and stop capturing until push to talk is released and pressed
  again.
- When companion speech is on (§6), also collect the held frames as one recording; on release,
  hand the recording to the speech worker (queue of **2**; full means a "speech busy" status
  message). A recording reaching **15 seconds** (720,000 samples) stops capture as above, sends
  the recording, and the status asks the player to release the key before speaking again.

### 4.4 Network

- On start, attach a `Client` over the configured stream with the configured protocol version.
  Failure: status message saying proximity voice is unavailable (and that local companion speech
  may still work); the network worker ends; the other workers keep running.
- Then one exchange every **40 ms** (sleep the remainder of the 40 ms after each exchange):
  take at most one packet from the capture queue; send it only if the scene is fresh and the
  packet was captured less than **200 ms** ago, else poll with `VOICES`.
- Received packets go to the playback worker with their arrival time, through a queue of
  **12**; when it is full, drop the rest of that reply.
- `Position` from an exchange: status says voice waits for the world position (set once, not
  every 40 ms); the channel stays open. The next successful exchange restores the connected
  message.
- Any other error: status says voice disconnected with the reason; the network worker ends.

### 4.5 Playback and mixing

- Keeps per speaker: an Opus decoder, the last accepted sequence, and a jitter queue of at most
  **3** decoded frames (adding a fourth drops the oldest). At most **64** speakers; packets from
  a 65th new speaker are ignored.
- **Collect before mixing:** wait for the first message (up to 40 ms when nothing is queued,
  1 ms when a speaker has frames or the companion is speaking), then take every further message
  already waiting, at most 12 more, before producing an output frame. Speakers whose packets
  arrived together therefore play in the same output frame instead of taking turns.
- A packet that arrived 200 ms ago or more is dropped. A packet whose sequence is not newer for
  its speaker (§2.3) is dropped. A decode failure is reported and the packet dropped.
- Each output frame needs a fresh scene. Without one: clear every speaker's queued frames,
  abandon the companion's utterance, clear lip sync, play nothing.
- With a scene: forget speakers not in the scene; for each speaker drop queued frames 200 ms old
  or more, take the oldest remaining frame and add it to a stereo frame with the gains of §3.4
  for the speaker's position in the scene and radius `DEFAULT_RADIUS` (30 m; the server's radius
  only decides who receives, §5.6). The companion's utterance, if any, is mixed the same way
  (§6). Clamp the sum to −1 to 1.
- If any gain was above 0, open the output if needed and play the frame. If the output cannot
  open or play: report it and stop playback. If nothing was audible while the companion is
  speaking, wait one frame time (40 ms) so the utterance keeps its pace.
- On stop, clear lip sync.

### 4.6 Starting and stopping

**Start** (only after the player enabled voice and the game has joined a server) takes: the
stream for the voice channel (a new stream of the game's connection), the session protocol
version text, the speech home folder, the companion task file, the companion id, and whether
companion speech is on. It:
- fails with an error if voice is already started (one instance per process);
- sets enabled, a status message saying it is connecting and which key talks (the old key was
  V; the key itself is the framework's);
- starts the playback, speech (§6), capture and network workers;
- returns a handle.

**Dropping the handle** stops every worker, releases push to talk, and sets enabled and
transmitting false, the scene none and lip sync none. Capture stays closed until a focused
push-to-talk press.

Status messages are for display; the writer words them, keeping their meanings as given in this
section and in §6.

### 4.7 Settings and environment

| Name | Set by | Meaning |
|---|---|---|
| `ROMEVI_PROXIMITY_VOICE` | launcher, else the framework's default `1` (`settings.rs` `SWITCHES`) | Feature switch `0`/`1` for proximity voice. Nothing reads it today; the framework should start voice only when it is `1` |
| `ROMEVI_COMPANION_VOICE` | launcher, else default `1` | Feature switch for companion speech (§6). Nothing reads it today |
| `ROMEVI_ASR_MODEL`, `ROMEVI_ASR_PYTHON`, `ROMEVI_TTS_PYTHON`, `ROMEVI_TTS_REFERENCE`, `ROMEVI_TTS_REFERENCE_TEXT_FILE`, `ROMEVI_TTS_ROOT` | launcher environment, else `client-settings.json` in the ROME VI home folder (`settings.rs` `VOICE`; the environment wins) | Local speech settings, read by companion speech (§6) |
| `ROMEVI_RVC_PYTHON`, `ROMEVI_RVC_ROOT`, `ROMEVI_RVC_MODEL`, `ROMEVI_RVC_INDEX`, `ROMEVI_RVC_INDEX_RATE` | environment only (not in `client-settings.json`'s list) | Optional voice conversion (§6) |

`client-settings.json` is a JSON object of those six names to strings, at most 64 KiB; any
other key is refused (`settings.rs`, owner's code, stays).

## 5. The server (per item)

### 5.1 `Server::set_voice(radius)`

Turns voice on at start-up with `radius` metres. The radius must be finite and 1 to 100
inclusive, else an error (`anyhow`, text the writer's). Voice can be turned on once this way:
if it is already on, an error saying voice is already configured. Called by the program with
`server.cfg`'s `voice_radius` (already range-checked there) and by tests with 30.

### 5.2 `Shared::set_voice_radius(radius)`

The console's `voice_radius <m>` (and `set voice_radius <m>`): if voice is on, change how far
voices carry from now on; if it is off, turn it on at that radius. A radius that is not finite
or outside 1 to 100 inclusive is refused with exactly the error text
`the voice radius is 1 to 100 metres` (the console prints the error's text) and changes
nothing. If voice was turned on by another caller between the check and the switch-on, an error
asking to try again. Voice cannot be turned off live (`docs/HOSTING.md`: "off when not set").
The kept `Shared::voice_radius` returns the radius, or none while voice is off; the console
shows it in `status` (`voice  30 m` or `off`), in the settings list, and as
`Voices carry 30 m.` / `Voice is off.`.

### 5.3 `Shared::serve_voice(wire, hello, link)`

Serves one voice stream (§2.1) for the seat `link` holds.

1. Check the hello (§5.4). If it fails, write `ERROR <code>` (`frame`, `version` or `key`) and
   return `Ok(())`. If it passes but voice is off, write `ERROR voice-off` and return `Ok(())`.
2. Write `VOICEJOINED <player id>`.
3. Then for each frame read with `read_next` (no time limit between requests):
   - Under the lobby lock, check the seat is still this connection's and not left (else write
     `ERROR key`, return `Ok(())`), and, when launcher leases are required, that the seat's player
     is in the lobby and its lease is valid (else write `ERROR launcher`, return `Ok(())`). When
     both fail, which one is sent is the writer's choice.
   - Under the same lock, build the voice roster: every player whose seat is not left, whose
     `loaded` epoch equals the current `world_epoch`, and who has an accepted pose; each with its
     id, pose position, the world epoch, and its routing bucket.
   - Give the roster to the relay (§5.6) and let it answer the frame for this player at the
     current time; write the answer. `Position` becomes `ERROR voice-position`; any other relay
     error becomes `ERROR voice`. Neither ends the stream.
4. When the client ends the stream, `read_next` fails: return that error unchanged (the
   owner's test expects `Err(Error::Io(e))` with kind `UnexpectedEof`). A write that fails
   returns its error.

Concurrency: every voice stream runs on its own thread and shares the one relay
(`Shared::voice`, a `Mutex`). Do not hold the lobby lock while waiting for the client, and do not
hold the relay lock while writing to the stream. Lock order when both are held: lobby, then
relay (or release the lobby before taking the relay, as the owner's other handlers do).

### 5.4 `Shared::voice_identity` (private; the writer may merge it into 5.3)

The hello must be exactly `VOICEJOIN <VERSION>`: a first word other than `VOICEJOIN`, a missing
version or extra fields give `Error::BadFrame`; another version gives `Error::Version`. Then
`link.seat()` must give a seat, and the lobby's seat for that id must be held by that connection
number and not be left; else `Error::Key`. Result: the player id and connection number. The
stream acts only for the seat its own connection holds; it never claims another, and the
hello carries no token.

### 5.5 `Presence` (the relay's view of one player)

Player id (u64), position (`[f32; 3]`, metres), world (u64, the world epoch) and routing
bucket (u32). Only server-accepted positions are ever given to the relay. Shape is the writer's.

### 5.6 `Relay`

The routing policy, independent of streams and clocks (the caller passes the time, so tests
can move it).

**Construction** with a radius: finite and 1 to 100 inclusive, else an error (old: the
`Position` variant; any error will do, callers map it to their own texts). `radius()` returns
it; changing it applies the same check and keeps the old radius on refusal.

**Roster update** (each request first gives the current roster):
- Takes at most the first **64** players of the given list (the caller lists them in player-id
  order). Skips id 0 and any player with a coordinate that is not finite or whose absolute value
  exceeds **100,000** m.
- A player new to the roster, or whose world or bucket changed since the previous update,
  starts with **fresh state**: no last sequence, an empty rate window, an empty queue.
- A player no longer in the roster loses its state.

**Nearness:** two players are near when they have the same world, the same bucket, and their
3-D distance is at most the radius (inclusive).

**Answering a request** `(speaker id, line, now)`:

| Step | Rule |
|---|---|
| 1 | Speaker not in the roster: `Position` (checked before the line itself) |
| 2 | Line longer than **2048** bytes: `Frame` |
| 3 | `VOICE <sequence> <data>`, exactly three fields: parse the packet (§2.2; malformed is `Frame`). Rate: count this speaker's accepted packets in the last second (those less than 1 s before `now`); with **30** already, `Rate`. Then replay (§2.3): not newer is `Sequence`. Rate is checked before replay. Accepted: record `now` and the sequence, and append `(now, speaker, packet)` to the queue of **every other player near the speaker**. A queue holds at most **12**; appending to a full one drops its oldest |
| 3' | `VOICES` with nothing after it: nothing is sent |
| 3'' | Anything else: `Frame` |
| 4 | For the requester's own queue: drop every entry older than **500 ms** (an entry exactly 500 ms old stays), whose speaker is no longer in the roster, or whose speaker is no longer near the requester. So audio queued for a listener is dropped once speaker and listener move out of range of each other, change world or bucket, or the speaker leaves |
| 5 | Reply `VOICES <n>` with the `n` = min(4, queue length) oldest entries as ` <speaker>:<sequence>:<base64>`, removing them from the queue |

An error at steps 1 to 3'' sends nothing and takes nothing from the queue. A speaker never
receives its own packets. Bounds together:

| Bound | Value |
|---|---|
| Players tracked | 64 |
| Coordinate limit | ±100,000 m |
| Request line | 2048 bytes |
| Packets accepted per speaker | 30 in any 1 s window |
| Queue per listener | 12 packets, oldest dropped |
| Packet freshness | 500 ms |
| Packets per reply | 4 |
| Radius | 1 to 100 m, set from `server.cfg` `set voice_radius` or the console |

## 6. Companion speech (separate: the coordinator decides whether the new crate includes it)

### 6.1 What it is

A local, opt-in conversation with a single in-game **companion** (a ped the framework would
identify by a speaker id in the scene). Push to talk records the player's English speech; when
released, the recording is transcribed on the player's own machine; if the companion is within
**10 m** the text is written to a **task file** for another program (an assistant) to act on.
That program's answer, written to a **reply file** (or given through "speak reply", §4.1), is
spoken by the companion: synthesized locally, optionally converted to a trained voice, played
from the companion's position through the same mixer as other speakers, with mouth-shape
(viseme) timings for lip sync. Everything runs in child processes on the speech worker; nothing
is sent over the network.

### 6.2 Does anything reach it today?

**No.** Nothing in the workspace, the launcher (`romevi-client/src-tauri`, `romevi-client/src`)
or the runtime repository calls the speech code or starts the voice workers; the only entry
points are the crate's own `worker::start` and the example program. The framework DLL only
copies the six `ROMEVI_ASR_*`/`ROMEVI_TTS_*` settings from `client-settings.json` into the
environment and sets the switch `ROMEVI_COMPANION_VOICE` to `1` by default, and nothing reads
that switch. The `ROMEVI_RVC_*` variables are read only by the speech code and set by nobody.

### 6.3 Speech worker requirements

- Runs only when companion speech is on (start parameter, §4.6). On start: prepare the speech
  home folder (create it, put the speech script there, §6.5), run the capability probe and show
  its output in the status message.
- **Reply file**: the task file's path with its extension replaced by `reply.txt` (for
  `task.txt`, `task.reply.txt`). Its content at start counts as already spoken.
- Loop, waking at least every **50 ms**:
  - A recording from capture: transcribe (§6.4). With text: if the scene is fresh and the
    companion's position is **less than 10 m** away (the gains of §3.4 with radius 10 are not
    both 0), write the text to the task file (replacing it) and report that the companion heard
    the message; write failure reported; otherwise report that the player must come within 10
    metres. No text: report no clear English speech. Errors reported.
  - Then the text to say: the pending "speak reply" text if any (taken), else the reply file's
    content if the file is at most **1024** bytes and differs from the last content seen.
    Non-blank: synthesize (§6.4) and hand `(companion id, utterance number, audio, visemes)` to
    playback without waiting (full queue: report that the reply was dropped). Utterance numbers
    count up from 1 per run, wrapping.
- **Playback of an utterance** (§4.5): a new one replaces the current one; 1920 samples per
  output frame from the current position, as 16-bit samples scaled to −1 to 1, with the gains
  for the companion's position in the scene and radius 30 m; when the first frame is played,
  set the lip-sync record (utterance number, start time, visemes); when the companion is not in
  the scene, the utterance ends at once; at its end clear lip sync.

### 6.4 Speech operations and their limits

| Operation | Input | Output | Rules |
|---|---|---|---|
| probe | none | text | The Windows script's `probe` output (§6.5) |
| transcribe | 1 to 720,000 samples (15 s at 48 kHz), else `Frame` | text or nothing | Writes `<home>/input.wav` (§6.6), runs the Python recogniser if `ROMEVI_ASR_PYTHON` is set, else the Windows script's `recognize`; removes `input.wav`; trims the output; more than 1024 bytes is `Frame`; empty is nothing |
| synthesize | text of 1 to 512 bytes, not blank, else `Frame` | samples and visemes | If `ROMEVI_TTS_PYTHON` is set: the Python synthesizer, **no visemes** (its timings are not known), no voice conversion. Else the Windows script's `synthesize`, then optional voice conversion; if conversion changed the length, scale every viseme offset and duration by converted length / original length (arithmetic overflow is `Frame`). Removes `output.wav` and `visemes.txt` afterwards |

**Viseme record**: offset and duration (durations, from milliseconds), viseme id and next viseme
id (each 0 to 21). The `visemes.txt` file is one record per line, `offset_ms,duration_ms,viseme,next_viseme`
as decimal integers; at most the first 1024 lines are read; a line that is not four integers or
has an id above 21 is `Frame`.

**Child processes** (all: no console window, `CREATE_NO_WINDOW`; stdout and stderr captured;
polled about every 25 ms; on time-out killed and waited for; a non-zero exit gives the speech
error with the first 512 characters of stderr):

| Process | Command line | Environment | Time limit | Files |
|---|---|---|---|---|
| Windows speech | `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File <home>\speech.ps1 <mode> <home>`; for `synthesize` the text on stdin | inherited | 30 s ("English speech timed out") | §6.5; stdout must be UTF-8 (else `Frame`) |
| Python recogniser | `<ROMEVI_ASR_PYTHON> <home>/asr.py <ROMEVI_ASR_MODEL> <home>/input.wav`, stdin empty | `USE_TF=0`, `PYTHONUTF8=1`, `HF_HUB_OFFLINE=1`, `OMP_NUM_THREADS=2`, `OPENBLAS_NUM_THREADS=2` | 30 s | writes `<home>/asr.py` (§6.5) before running; stdout is the text. Missing `ROMEVI_ASR_PYTHON` or `ROMEVI_ASR_MODEL`: speech error naming what is not configured |
| Python synthesizer | in folder `<ROMEVI_TTS_ROOT>`: `<ROMEVI_TTS_PYTHON> <root>/synthesize.py --reference <ROMEVI_TTS_REFERENCE> --reference-text <text of ROMEVI_TTS_REFERENCE_TEXT_FILE> --text-file <home>/zero-shot-input.txt --output <home>/zero-shot.wav`, stdin empty, stdout discarded, stderr to `<home>/zero-shot.stderr.txt` | `HF_HOME=<root>/cache/huggingface`, `TORCH_HOME=<root>/cache/torch`, `XDG_CACHE_HOME=<root>/cache`, `TEMP` and `TMP` = `<root>/cache/tmp` (created), `HF_HUB_OFFLINE=1`, `TRANSFORMERS_OFFLINE=1`, `PYTHONUTF8=1`, `OMP_NUM_THREADS=2`, `OPENBLAS_NUM_THREADS=2`, `PATH` = `<root>/bin` then the inherited `PATH` | 120 s | the reference transcript is read (at most 1025 bytes), trimmed, must be 1 to 1024 bytes (else `Frame`); the text to say is written to the input file; the output must be a wave of §6.6. Afterwards remove, ignoring missing ones: `zero-shot.24k.wav`, `zero-shot.json`, `zero-shot.wav`, the stderr file, the input file (no conversation text or audio is kept). Failure text: the first 512 characters of at most 4096 bytes of the stderr file. Each of the four variables missing: speech error naming it |
| Voice conversion (optional) | only if `ROMEVI_RVC_PYTHON` is set; in folder `<ROMEVI_RVC_ROOT>`: `<ROMEVI_RVC_PYTHON> <rvc root>/infer/cli.py --model <ROMEVI_RVC_MODEL> --index <ROMEVI_RVC_INDEX> --input <home>/rvc-input.wav --output <home>/rvc-output.wav --f0-method rmvpe --resample-sr 48000 --overwrite --pitch 0 --index-rate <rate>`, stdin empty, stdout discarded | `PYTHONPATH=<rvc root>`, `PYTHONUTF8=1`, `USE_TF=0`, `OMP_NUM_THREADS=2`, `OPENBLAS_NUM_THREADS=2`, `HF_HUB_OFFLINE=1`, `RVC_AUDIO_FORCE_CPU=1` | 90 s | `ROMEVI_RVC_INDEX_RATE` defaults to `0.625` and must be a finite number from 0.5 to 0.75 (else `Frame`); it is passed as the text given. Root, model and index required (speech error naming the missing one). Both wave files removed afterwards (missing ones ignored). Without `ROMEVI_RVC_PYTHON` the audio passes unchanged |

### 6.5 The two scripts (written into the speech home folder by the crate)

**`speech.ps1`** (PowerShell, `System.Speech`), arguments `<mode> <home>`, mode one of `probe`,
`recognize`, `synthesize`; any error ends it with a non-zero exit and a message on stderr; output
UTF-8 without BOM.
- `probe`: prints one line about the first enabled installed voice whose culture's two-letter
  language is `en` (its name, or that none is available), and one about the first installed
  English recogniser (its name, or that recognition is unavailable and the Windows English
  speech component should be installed or repaired). Exits 0.
- `recognize`: uses the first installed English recogniser (none: error telling the player to
  install an English speech language component), a free dictation grammar, input from
  `<home>/input.wav`; prints the recognised text only if its confidence is at least **0.55**.
- `synthesize`: reads the whole of stdin; more than 512 characters is an error; uses the first
  enabled English voice (none: error); writes the speech as 48 kHz, 16-bit, mono to
  `<home>/output.wav`, and every viseme event (audio position in ms, duration in ms, viseme,
  next viseme) as lines of `visemes.txt` in the format of §6.4, in order.

**`asr.py`** (Python), arguments `LOCAL_MODEL RECORDING.wav` (otherwise a usage error): reads
the wave as 32-bit floats (`soundfile`); requires one channel, 48,000 Hz and 1 to 720,000
samples (else an error saying at most 15 seconds of mono 48 kHz audio is expected); resamples
to 16 kHz (by 1/3, `scipy.signal.resample_poly`); transcribes with a Whisper model loaded from
the local folder only (`transformers` `WhisperProcessor` and
`WhisperForConditionalGeneration`, `local_files_only`), with an attention mask and at most 128
new tokens; prints the first result, trimmed.

The writer may replace the scripts with other means (for example calling the same Windows
speech API from Rust, or another recogniser) as long as the operations of §6.4 and the
external interfaces above (variables, folders, the Python programs' command lines) are kept.

### 6.6 Wave files

| | Rule |
|---|---|
| Write | Canonical 44-byte RIFF header: `RIFF`, size, `WAVE`, `fmt ` chunk of 16 bytes (PCM = 1, 1 channel, 48,000 Hz, 96,000 bytes/s, block 2, 16 bits), `data` chunk, samples little-endian. At most 30 s (2,880,000 data bytes), else `Frame` |
| Read | Whole file at most 3,000,000 bytes; starts with `RIFF`, `WAVE` at bytes 8 to 11; chunks walked in order, each padded to an even size; the `fmt ` chunk must say PCM, 1 channel, 48,000 Hz, 16 bits (at least 16 bytes); a `data` chunk of even length must exist; a chunk running past the end, or any of the above failing, is `Frame`. Returns the 16-bit samples |

### 6.7 The example

`examples/speech_sample.rs` (old): a manual smoke test that joins no server and records nothing:
`speech_sample <speech folder> <output wav> <English sentence>` (exactly three arguments, the
sentence UTF-8); synthesizes the sentence, writes it as a wave (§6.6), prints
`samples=<n> visemes=<m>`. The writer may provide an equivalent or drop it with §6.

## 7. Tests

### 7.1 Owner-written tests that stay and must pass unchanged

| File | Test | What it needs from this package |
|---|---|---|
| `crates/romevi-server/src/stream_tests.rs` | `voice_attaches_over_any_stream` | Before a join, `attach_over` on a stream of the connection gets `ERROR key` → `Authentication`, and the server side returns `Ok(())`. After `JOIN`, `attach_over` succeeds with `player` equal to the joined id; `exchange(None)` gives `Position` (not in the world); after the client is dropped the server side returns `Err(Io(UnexpectedEof))` |
| `crates/romevi-server/src/quic_tests.rs` | `a_game_joins_asks_listens_moves_talks_and_is_looked_at_over_quic` | With voice on at 30 m, two players loaded and synchronised, `attach_over` over `open_stream()` gives the first player's id and `exchange(None)` succeeds (so a loaded player with an accepted pose is in the roster) |
| `crates/romevi-server/src/console.rs` | `commands_change_a_running_server` (lines 1704-1707) | `voice_radius 30` on a server without voice turns it on at 30; `voice_radius 500` is refused and leaves 30 |
| `crates/romevi-server/src/config.rs` | `the_starter_server_cfg_loads_with_the_defaults` | `voice_radius` 30 from the starter file (config, not this package; must keep passing) |
| `crates/romevi-client/src/settings.rs` | `fills_in_only_what_the_launcher_left_out`, `voice_settings_take_only_known_keys_and_the_environment_wins` | The switch and settings names of §4.7 (not this package; must keep passing) |

### 7.2 Tests the new crate should have (in words)

1. **Channel survives a position gap**: over an in-memory two-way stream, a fake server expects
   `VOICEJOIN 17` and answers `VOICEJOINED 1`, then answers the first `VOICES` with
   `ERROR voice-position` and the second with `VOICES 0`. Check `player` is 1, the first
   exchange is `Position`, the second an empty list.
2. **A refusal says why**: the fake server answers the hello with `ERROR key` → `Authentication`;
   `ERROR version` and `ERROR frame` → `Protocol`; a version argument that is not 1 to 8 digits
   → `Protocol` with nothing written (use a stream nobody answers).
3. **Bad `VOICEJOINED`**: missing id, id 0, extra field → `Frame`.
4. **Packet bounds**: 1276 bytes and 0 bytes refused; non-base64 data refused; base64 text
   longer than 1700 characters refused; a non-numeric or over-u32 sequence refused.
5. **Reply parsing**: a reply with more entries than its count, a speaker 0, a count above 4,
   an entry with four parts, a line over 8192 bytes → `Frame`; `ERROR voice` → `Protocol`;
   a packet with bytes 0, 255, 1, 7 and sequence `u32::MAX` round-trips through a `VOICES 1`
   reply with speaker 7 to an equal `Received`.
6. **Codec**: 1920 zero samples encode to a packet of at most 1275 bytes that decodes to 1920
   samples all within ±0.01; a buffer of another length is refused.
7. **Gains**: speaker exactly at the radius → `[0, 0]`; at heading 0, a speaker 10 m at +y →
   right louder, at −y → left louder; constant power (left² + right² ≈ volume²); non-finite input
   or radius 0 → `[0, 0]`; speaker on the listener → equal gains.
8. **Push to talk survives position loss**: with push to talk held, voice enabled, recording
   at some level and transmitting, alternately set and clear the scene many times; held,
   transmitting and the capture level stay, and the scene ends cleared.
9. **Ready speakers mix together**: queue one packet each from two speakers, run one
   collection step of playback; both speakers have exactly one decoded frame and the queue is
   empty.
10. **Replay on the receiving side**: a speaker's packet with the same or an older sequence is
    dropped, a wrapped newer one (4294967295 then 0) is kept.
11. (If §6 is kept) **Wave files**: write then read returns the samples; a file with another
    rate, two channels, 8 bits, an odd data length, a truncated chunk, or over 3,000,000 bytes
    is refused; writing over 30 s is refused. **Viseme scaling**: halving the length halves
    offsets and durations.

### 7.3 Server relay tests to rewrite (from these descriptions, not from the old file)

Use radius 30, players on the x axis, one world, bucket 0 unless said, and a fixed `now`.

1. **Only nearby players in the same world hear**: players 1 (x 0), 2 (x 10), 3 (x 40),
   4 (x 10, world 2). 1 sends a packet. 2's poll returns one packet from speaker 1 (parse it with
   `parse_reply`); 3's and 4's polls are exactly `VOICES 0`. A request from player 5, not in the
   roster, is `Position`.
2. **Only within a routing bucket**: players 1 (x 0), 2 (x 10), 3 (x 5, bucket 7). 1 sends; 2
   hears 1; 3 gets `VOICES 0`; 3 sends; 1 gets `VOICES 0`. Update with 3 back in bucket 0: 1
   sends its next sequence; 3 hears speaker 1.
3. **Moving out of range drops queued audio; old packets expire**: 1 (x 0), 2 (x 10); 1 sends;
   update with 2 at x 100; 2's poll is `VOICES 0`; update with 2 back at x 10; 1 sends sequence
   2; 2's poll one second later is `VOICES 0`.
4. **Replay, rate and queue bounds**: 1 and 2 near; 1 sends sequences 0 to 29 at the same
   instant (all accepted); sequence 30 at that instant is `Rate`; 2's queue holds 12 (check it
   through the relay's own means, for example by polling three times and counting 4 + 4 + 4,
   then `VOICES 0`); one second later sequence 29 is `Sequence`.
5. **Four per reply, oldest first**: with 6 packets queued, a poll returns 4 in sequence order,
   the next poll the other 2.
6. **Freshness edge**: a packet polled exactly 500 ms after it was sent is delivered; at 501 ms
   it is not.
7. **State resets on world or bucket change**: after a speaker's world changes, its next packet
   with a lower sequence is accepted.
8. **Radius**: `new`/`set_radius` refuse 0.5, 100.5, NaN and infinity and accept 1 and 100;
   distance exactly equal to the radius is near.
9. **Malformed requests**: a line over 2048 bytes, `VOICE` with two or four fields, `VOICES x`,
   an unknown word → `Frame`; none of them takes from the queue.
10. **Roster bounds**: a player with id 0 or a coordinate over 100,000 m is not tracked (its
    requests are `Position`).

Server stream tests the writer should add (in `stream_tests.rs` style, in a new test or file):
`ERROR voice-off` when voice is off with a valid seat; `ERROR version` for `VOICEJOIN 17`;
`ERROR frame` for `VOICEJOIN 18 extra`; after the seat is resumed on another connection the
next request gets `ERROR key` and the stream ends with `Ok(())`.
