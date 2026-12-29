// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The game's link to the ROME VI launcher. Online play needs the launcher open: it signs the
//! player in and holds the server's presence lease. The launcher passes a private pipe and a
//! secret (`ROMEVI_LAUNCHER_PIPE`, `ROMEVI_LAUNCHER_SECRET`); every line on it is authenticated
//! with HMAC-SHA256 under that secret, and counters only go up, so nothing can be replayed.
//!
//! - Presence, on one connection kept open: `PING <n> <nonce> <mac("game:n:nonce[:music:v]")> [v]`,
//!   answered `OK <n> <mac("launcher:n:nonce")>`. When it closes the launcher treats the game as
//!   gone, and when the launcher stops answering the game leaves its server.
//! - Requests, one per new connection: `REQUEST <n> <nonce> <mac("request:n:nonce:payload")>
//!   <payload>` (base64url JSON), answered `RESPONSE <n> <encoded>
//!   <mac("response:n:nonce:encoded")>`. A request an older launcher does not know is answered
//!   `{"ok": false, ...}` (refused).

use std::{
    io::{BufRead, BufReader, Read, Write},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use super::launcher_stream::{Stream, connect};

/// What players see when the launcher is not there.
pub const REQUIRED: &str = "Keep the ROME VI launcher open to play online.";
/// The code of a launcher's refusal when the ROME VI portal cannot be reached, so no server can
/// be joined.
const PORTAL_UNREACHABLE: &str = "portal_unreachable";
/// How a launcher's refusal begins when the portal cannot be reached, for launchers that give no
/// code: the words of launchers from now on, and those of older ones.
const PORTAL_UNREACHABLE_WORDS: [&str; 2] = [
    "The ROME VI portal cannot be reached",
    "Could not reach the ROME VI portal",
];
/// The code of a launcher's refusal when the server took too long to answer it.
const SERVER_SILENT: &str = "server_silent";
/// How such a refusal begins, for launchers that give no code.
const SERVER_SILENT_WORDS: &str = "The server did not answer";
/// The launcher's own frame limit (8 KiB), and room for the line's other fields.
const LINE_LIMIT: usize = 8192 + 256;
/// The launcher's secret: 32 bytes, given as hex.
const SECRET_BYTES: usize = 32;
/// The longest pipe name taken from the environment.
const MAX_ENDPOINT: usize = 200;
/// The longest request sent, encoded.
const MAX_PAYLOAD: usize = 1024;
/// The characters of a launcher's refusal kept for the log.
const MAX_REFUSAL: usize = 200;
/// The loading music's loudest volume.
const MAX_MUSIC_VOLUME: u8 = 100;
/// A nonce's random bytes, before they are written as hex.
const NONCE_BYTES: usize = 16;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{REQUIRED}")]
    Missing,
    #[error("{REQUIRED}")]
    Io(#[from] std::io::Error),
    #[error("{REQUIRED}")]
    Protocol,
    /// The launcher answered and refused, with a message for the player.
    #[error("{0}")]
    Refused(String),
    /// The server did not answer the launcher, or not in time: it may the next moment. The
    /// launcher's words.
    #[error("{0}")]
    Silent(String),
    /// Telemetry is off at the portal (`telemetry_disabled`).
    #[error("telemetry is off")]
    Disabled,
    /// The launcher cannot reach the ROME VI portal, so no server can be joined: its words, and
    /// whether it found the player's own internet connection down.
    #[error("{words}")]
    Portal { words: String, offline: bool },
}

/// The numbers of the game's requests, for the whole game run: the launcher takes a request
/// only with a number above every one before it, so the sessions of one run (a switch starts a
/// new one) and the switch's own thread count on together.
pub fn counter() -> Arc<AtomicU64> {
    static COUNTER: OnceLock<Arc<AtomicU64>> = OnceLock::new();
    COUNTER.get_or_init(Arc::default).clone()
}

/// The number of the game's next request.
pub fn next_number() -> u64 {
    counter().fetch_add(1, Ordering::AcqRel) + 1
}

/// The pipe and secret, from the environment the launcher started the game with.
#[derive(Clone)]
pub struct Link {
    endpoint: String,
    secret: [u8; SECRET_BYTES],
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

/// The link the game asked for ([`Link::attach`]): none when its launcher started it, until that one
/// was closed.
static ATTACHED: Mutex<Option<Link>> = Mutex::new(None);
/// The launcher of the link stopped answering.
static LOST: AtomicBool = AtomicBool::new(false);

/// The launcher does not answer any more. Only a game in single player asks for another
/// (`crate::selfhost::companion`): a server's session is bound to its launcher.
pub fn lost() {
    LOST.store(true, Ordering::Release);
}

/// Whether [`lost`] was said since the link was attached.
pub fn is_lost() -> bool {
    LOST.load(Ordering::Acquire)
}

impl Link {
    /// This game's link: the one it asked for last, else the one its launcher started it with.
    pub fn of_game() -> Result<Self, Error> {
        let attached = ATTACHED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        attached.clone().map_or_else(Self::from_env, Ok)
    }

    /// The link the game asked for is this one from now on.
    pub fn attach(self) {
        *ATTACHED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(self);
        LOST.store(false, Ordering::Release);
    }

    fn from_env() -> Result<Self, Error> {
        let endpoint =
            crate::platform::settings::text("ROMEVI_LAUNCHER_PIPE").ok_or(Error::Missing)?;
        let secret =
            crate::platform::settings::text("ROMEVI_LAUNCHER_SECRET").ok_or(Error::Missing)?;
        Self::new(endpoint, &secret)
    }

    pub fn new(endpoint: String, secret_hex: &str) -> Result<Self, Error> {
        let mut secret = [0u8; SECRET_BYTES];
        hex::decode_to_slice(secret_hex, &mut secret).map_err(|_| Error::Missing)?;
        let ours = endpoint.starts_with(r"\\.\pipe\romevi-")
            || endpoint.starts_with("/tmp/romevi-")
            || super::launcher_stream::loopback(&endpoint).is_some();
        if !ours || endpoint.len() > MAX_ENDPOINT {
            return Err(Error::Missing);
        }
        Ok(Self { endpoint, secret })
    }

    fn mac(&self, text: &str) -> String {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC takes any key length");
        mac.update(text.as_bytes());
        hex::encode(mac.finalize().into_bytes())
    }

    fn verify(&self, text: &str, proof: &str) -> bool {
        let Ok(proof) = hex::decode(proof) else {
            return false;
        };
        let mut mac =
            Hmac::<Sha256>::new_from_slice(&self.secret).expect("HMAC takes any key length");
        mac.update(text.as_bytes());
        mac.verify_slice(&proof).is_ok()
    }

    /// Open the presence connection. Call [`Presence::ping`] at least every two seconds.
    pub fn presence(&self) -> Result<Presence, Error> {
        Ok(Presence {
            link: self.clone(),
            stream: BufReader::new(connect(&self.endpoint)?),
            counter: 0,
        })
    }

    /// Ask the launcher to do something for the game; blocks until it answers (up to a minute).
    pub fn request(&self, counter: u64, request: &Request) -> Result<serde_json::Value, Error> {
        let payload =
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(request).map_err(|_| Error::Protocol)?);
        if payload.len() > MAX_PAYLOAD {
            return Err(Error::Protocol);
        }
        let nonce = nonce()?;
        let mut stream = BufReader::new(connect(&self.endpoint)?);
        let proof = self.mac(&format!("request:{counter}:{nonce}:{payload}"));
        stream
            .get_mut()
            .write_all(format!("REQUEST {counter} {nonce} {proof} {payload}\n").as_bytes())?;
        let line = read_line(&mut stream)?;
        let mut fields = line.split(' ');
        let (Some("RESPONSE"), Some(n), Some(encoded), Some(proof), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(Error::Protocol);
        };
        if n != counter.to_string()
            || !self.verify(&format!("response:{counter}:{nonce}:{encoded}"), proof)
        {
            return Err(Error::Protocol);
        }
        let reply: Reply = serde_json::from_slice(
            &URL_SAFE_NO_PAD
                .decode(encoded)
                .map_err(|_| Error::Protocol)?,
        )
        .map_err(|_| Error::Protocol)?;
        match reply {
            Reply {
                ok: true, value, ..
            } => Ok(value.unwrap_or(serde_json::Value::Null)),
            refused => Err(refusal(refused)),
        }
    }
}

/// What a launcher's refusal means for the game.
fn refusal(reply: Reply) -> Error {
    let words: String = reply
        .error
        .unwrap_or_default()
        .chars()
        .take(MAX_REFUSAL)
        .collect();
    match reply.code.as_deref() {
        Some("telemetry_disabled") => Error::Disabled,
        Some(PORTAL_UNREACHABLE) => Error::Portal {
            words,
            offline: reply.offline,
        },
        Some(SERVER_SILENT) => Error::Silent(words),
        _ if words.starts_with(SERVER_SILENT_WORDS) => Error::Silent(words),
        _ if PORTAL_UNREACHABLE_WORDS
            .iter()
            .any(|start| words.starts_with(start)) =>
        {
            Error::Portal {
                words,
                offline: reply.offline,
            }
        }
        _ => Error::Refused(words),
    }
}

/// One recording that runs, as the launcher is told of it ([`Request::CaptureRunning`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RunningCapture {
    pub id: u64,
    /// What it records (`romevi_session::capture::Kind::name`).
    pub kind: String,
    /// How long it has run.
    pub seconds: u64,
}

/// What the game asks of the launcher.
#[derive(Debug, Serialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum Request {
    /// Sign in to `address` and open its lease; answered with [`Joined`].
    /// `role` is always [`romevi_session::PLAYER_ROLE`]; released launchers require it.
    /// `protocol` is this build's [`romevi_session::VERSION`]: a launcher refuses the join, with
    /// words for the player, when the server speaks another. An older launcher ignores it.
    Join {
        address: String,
        role: String,
        protocol: String,
    },
    /// Give the lease back.
    Leave { lease: String },
    /// Whether the ROME VI portal can be reached now, before the game takes its seat back:
    /// answered with nothing, or refused with [`Error::Portal`]. An older launcher does not know
    /// it and refuses.
    Portal,
    /// A telemetry token for this player on this server, from the portal (romevi-portal
    /// `docs/telemetry.md`): answered `{token, expires_in, url}`. A launcher whose player turned
    /// telemetry off answers `telemetry_disabled` without asking the portal.
    Telemetry,
    /// Whether the player allows telemetry now (the launcher's Settings › Privacy): answered
    /// `{telemetry: bool}`. An older launcher does not know it and refuses.
    TelemetryConsent,
    /// The player's voice settings now (the launcher's Settings › Voice): answered with whether
    /// voice is on, how they talk, the talk key, the devices and volumes
    /// (`crate::voice::settings`). An older launcher does not know it and refuses.
    VoiceSettings,
    /// The game is not on the server, and closes (it could not join or lost the server, or it ended
    /// itself: `crate::platform::fatal`): why, in words for the player, for the launcher to show.
    /// The game's last request. An older launcher does not know it and refuses; the game closes all
    /// the same.
    Offline { reason: String },
    /// What the player allows this server now, as the launcher asked them before the join: answered
    /// `{server, key, allowed, answered, late_files_left}`, `key` what the launcher knows this server by, `allowed` and `answered` lists of a `kind` and,
    /// for a site, `what` (`crate::pages::permissions`). A game whose launcher refuses it does not join.
    Permissions,
    /// The program number `at` among the mods of the server this game was started for, as the player
    /// allowed it (`crate::mods`): answered `{server, mark, count, mod}`, `mod` null past the last one.
    /// An older launcher does not know it and refuses: it lets nobody on a server with programs.
    Mods { at: u64 },
    /// Every recording of the player that runs now (none: the last one ended), whatever the player
    /// answered: the launcher's Settings › Privacy lists them. Answered `{listed, end}`, the ids it
    /// lists and those the player ended there (`crate::pages::capture::listed`).
    CaptureRunning { running: Vec<RunningCapture> },
    /// The server the launcher knows as `server` (`key` in its answer to [`Request::Permissions`]) took a
    /// screenshot of the player's game `ago` seconds ago: the launcher's Settings › Privacy says when the
    /// last one was. It may be told after the game left that server.
    CaptureTaken { server: String, ago: u64 },
    /// Whether the game may take the server's files as they are now: `total` bytes in all, `missing`
    /// of them still to come in `files` files, after `loaded` bytes since it came to this server.
    /// Answered `{decision}`: "allow" or "refuse", from what the player allowed before the join
    /// (`crate::assets::consent`).
    AssetsConsent {
        total: u64,
        missing: u64,
        files: usize,
        loaded: u64,
    },
    /// The server is reached through its router ([`Joined::punch`]): this is where the game's
    /// new socket is seen from outside (`ip:port`), for the launcher to give the portal, which
    /// has the server knock on it. Answered once the server has been asked. An older launcher
    /// never asks the game to punch, so never hears this.
    Punch { outside: String },
    /// Whether the player chose another server to switch to (the launcher's Switch button):
    /// answered with [`SwitchAnswer`]. Asked about once a second by the switch's thread for the
    /// game's whole run, which also tells what the game can do now: switch in place
    /// (`in_place`, or `why` not), whether the player is in a server's world (`in_world`), and
    /// the build's protocol. An older launcher does not know it and refuses; the thread stops.
    Switch {
        protocol: String,
        in_place: bool,
        why: Option<String>,
        in_world: bool,
        /// The game was started into single player: a server with something only a start takes in needs a
        /// restart.
        started_alone: bool,
        /// On a server: whether the game can go back to single player by itself now. Left out in
        /// single player.
        #[serde(skip_serializing_if = "Option::is_none")]
        leave_in_place: Option<bool>,
        /// Why it cannot: a word for the launcher's log.
        #[serde(skip_serializing_if = "Option::is_none")]
        leave_why: Option<String>,
        /// How the game is connected to its server now, for what the launcher shows. Left out in
        /// single player. An older launcher does not read it.
        #[serde(skip_serializing_if = "Option::is_none")]
        connection: Option<ConnectionState>,
        /// While the connection is lost: the seconds left to get back on.
        #[serde(skip_serializing_if = "Option::is_none")]
        seconds_left: Option<u64>,
    },
    /// The game is not on its server any more, for good, and why, in words for the player: the
    /// launcher takes it back to single player as when the player leaves, with the order to leave
    /// on [`Request::Switch`]. Asked only by a game another launcher started
    /// (`crate::frame::switch::drop_from_server`). An older launcher does not know it and refuses;
    /// the game closes then.
    ServerLost { reason: String },
    /// The player's own overlay (`crate::pages::social`), asked about once a
    /// second for the game's whole run and at once when the player opens it: answered at once with
    /// its key, how many messages wait, and the names of the running host's links (null while
    /// none runs). `start`: the host is to run now; the launcher starts it when it does not.
    /// `width` and `height` are the game's frame. No order of a server's leads to this. An older
    /// launcher does not know it and refuses: the game has no overlay then.
    Social {
        start: bool,
        width: u32,
        height: u32,
    },
    /// What else is in the game when it runs in another runtime, as a mod
    /// (`crate::platform::self_check`): other mods and loaders, and VISE's files. Said before a
    /// join, so the launcher can tell the player what to turn off. An older launcher does not know
    /// it and refuses; the game keeps to its own rule all the same.
    /// `viper`: those of the loaders that VIper's own switch leaves out of a start.
    SelfCheck {
        loaders: Vec<String>,
        viper: Vec<String>,
        vise: Vec<String>,
    },
    /// How far switch `id` got: `covered`, `left`, `cleared`, `joining`, `done` or `failed`
    /// (with the reason). Answered `{}`.
    SwitchState {
        id: u64,
        stage: String,
        reason: Option<String>,
    },
}

/// How the game is connected to its server, as the launcher shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectionState {
    Connecting,
    Connected,
    Lost,
}

/// The launcher's answer to [`Request::Switch`]: none, or the server to go to.
#[derive(Debug, Deserialize)]
pub struct SwitchAnswer {
    #[serde(default)]
    pub switch: Option<SwitchTo>,
    /// The player pressed Leave: back to single player. Given once.
    #[serde(default)]
    pub leave: Option<LeaveTo>,
}

/// The order to go back to single player.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct LeaveTo {
    /// The launcher's number for it, of the switches' own count.
    pub id: u64,
    /// In the running game, or by a restart that is the launcher's to carry out.
    pub way: SwitchWay,
}

/// A server the player chose to switch to, and how.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SwitchTo {
    /// The launcher's number for this switch, told back in [`Request::SwitchState`].
    pub id: u64,
    /// `host:port`, as `ROMEVI_SERVER` names a server.
    pub address: String,
    /// The server's world (32 hex), as `ROMEVI_SERVER_WORLD`.
    #[serde(default)]
    pub world: Option<String>,
    /// The server's name, for the cover.
    pub name: String,
    /// Whether the player allows telemetry, as `ROMEVI_TELEMETRY`.
    #[serde(default = "allowed")]
    pub telemetry: bool,
    /// Whether voice starts on, as `ROMEVI_PROXIMITY_VOICE`.
    #[serde(default = "allowed")]
    pub proximity_voice: bool,
    pub way: SwitchWay,
}

fn allowed() -> bool {
    true
}

/// How the launcher switches.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SwitchWay {
    /// The game cleans up and joins the new server itself.
    InPlace,
    /// The launcher closes the game and starts it into the new server; the game only covers
    /// the screen until then.
    Restart,
}

/// The launcher's answer to [`Request::Join`].
#[derive(Debug, Deserialize)]
pub struct Joined {
    pub name: String,
    pub ticket: Option<String>,
    pub lease: Option<String>,
    /// The server's key (64 hex), as the portal lists it: the game connects only to a server
    /// that proves it. An older launcher sends none.
    #[serde(default)]
    pub key: Option<String>,
    /// The server is behind a router that forwards no port (the portal lists it as punchable):
    /// the game punches through it ([`romevi_link::punch`]), asking these STUN servers. An
    /// older launcher sends none, and the game connects as always.
    #[serde(default)]
    pub punch: Option<PunchWith>,
}

/// How the launcher says to punch through the server's router.
#[derive(Debug, Deserialize, Default)]
pub struct PunchWith {
    /// The STUN servers to ask (`host:port`); the default ones when empty.
    #[serde(default)]
    pub stun: Vec<String>,
}

#[derive(Deserialize)]
struct Reply {
    ok: bool,
    value: Option<serde_json::Value>,
    error: Option<String>,
    code: Option<String>,
    /// With [`PORTAL_UNREACHABLE`]: the player's own internet connection is down. Left out by a
    /// launcher that cannot tell, and by older ones.
    #[serde(default)]
    offline: bool,
}

pub struct Presence {
    link: Link,
    stream: BufReader<Stream>,
    counter: u64,
}

impl Presence {
    /// Tell the launcher the game is still here; `music` (0..=100) sets the loading music volume.
    pub fn ping(&mut self, music: Option<u8>) -> Result<(), Error> {
        self.counter += 1;
        let counter = self.counter;
        let nonce = nonce()?;
        let (suffix, field) = match music {
            Some(volume) => (
                format!(":music:{}", volume.min(MAX_MUSIC_VOLUME)),
                format!(" {}", volume.min(MAX_MUSIC_VOLUME)),
            ),
            None => (String::new(), String::new()),
        };
        let proof = self.link.mac(&format!("game:{counter}:{nonce}{suffix}"));
        self.stream
            .get_mut()
            .write_all(format!("PING {counter} {nonce} {proof}{field}\n").as_bytes())?;
        let line = read_line(&mut self.stream)?;
        let expected = self.link.mac(&format!("launcher:{counter}:{nonce}"));
        if line != format!("OK {counter} {expected}") {
            return Err(Error::Protocol);
        }
        Ok(())
    }
}

fn nonce() -> Result<String, Error> {
    let mut bytes = [0u8; NONCE_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| Error::Protocol)?;
    Ok(hex::encode(bytes))
}

fn read_line(stream: &mut BufReader<Stream>) -> Result<String, Error> {
    let mut line = String::new();
    stream
        .by_ref()
        .take(LINE_LIMIT as u64)
        .read_line(&mut line)?;
    if !line.ends_with('\n') {
        return Err(Error::Protocol);
    }
    line.pop();
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> Link {
        Link::new(r"\\.\pipe\romevi-1-test".into(), &"ab".repeat(32)).unwrap()
    }

    #[test]
    fn only_the_launchers_own_endpoints_and_full_secrets_are_accepted() {
        assert!(Link::new(r"\\.\pipe\other".into(), &"ab".repeat(32)).is_err());
        assert!(Link::new(r"\\.\pipe\romevi-1".into(), "abcd").is_err());
        assert!(Link::new("/tmp/romevi-1.sock".into(), &"00".repeat(32)).is_ok());
        assert!(Link::new("tcp:127.0.0.1:4000".into(), &"00".repeat(32)).is_ok());
        assert!(Link::new("tcp:192.0.2.7:4000".into(), &"00".repeat(32)).is_err());
    }

    #[test]
    fn proofs_match_the_launchers_hmac_and_reject_changes() {
        let link = link();
        // HMAC-SHA256(key = 0xab * 32, "game:1:00") as the launcher computes it.
        let proof = link.mac("game:1:00");
        assert_eq!(proof.len(), 64);
        assert!(link.verify("game:1:00", &proof));
        assert!(!link.verify("game:2:00", &proof));
        assert!(!link.verify("game:1:00", "zz"));
    }

    #[test]
    fn a_join_answer_carries_the_servers_key_or_none_from_an_older_launcher() {
        let key = "cd".repeat(32);
        let joined: Joined = serde_json::from_value(serde_json::json!({
            "name": "player", "ticket": "t", "lease": "l1.x", "key": key
        }))
        .unwrap();
        assert_eq!(joined.key.as_deref(), Some(key.as_str()));
        let older: Joined = serde_json::from_value(serde_json::json!({
            "name": "player", "ticket": null, "lease": null
        }))
        .unwrap();
        assert_eq!(older.key, None);
        assert!(older.punch.is_none());
        let punched: Joined = serde_json::from_value(serde_json::json!({
            "name": "player", "ticket": "t", "lease": "l1.x", "key": key,
            "punch": { "stun": ["stun.example.net:3478"] }
        }))
        .unwrap();
        assert_eq!(punched.punch.unwrap().stun, ["stun.example.net:3478"]);
    }

    fn refused(error: &str, code: Option<&str>) -> Error {
        refusal(Reply {
            ok: false,
            value: None,
            error: Some(error.into()),
            code: code.map(Into::into),
            offline: false,
        })
    }

    #[test]
    fn a_refusal_because_the_portal_cannot_be_reached_is_told_apart() {
        assert!(matches!(
            refused("Le portail est injoignable.", Some("portal_unreachable")),
            Error::Portal { words, offline: false } if words == "Le portail est injoignable."
        ));
        // The launcher found the player's own connection down.
        let offline: Reply = serde_json::from_value(serde_json::json!({
            "ok": false, "error": "", "code": "portal_unreachable", "offline": true
        }))
        .unwrap();
        assert!(matches!(
            refusal(offline),
            Error::Portal { offline: true, .. }
        ));
        // Launchers that give no code: by their words, the new ones and the older ones.
        for words in [
            "The ROME VI portal cannot be reached, so no server can be joined right now.",
            "Could not reach the ROME VI portal: timed out",
        ] {
            assert!(
                matches!(refused(words, None), Error::Portal { .. }),
                "{words}"
            );
        }
        assert!(matches!(
            refused("telemetry is turned off", Some("telemetry_disabled")),
            Error::Disabled
        ));
        // The server was too slow for the launcher.
        for (words, code) in [
            ("The server did not answer in time.", None),
            ("The server did not answer.", None),
            ("Le serveur n'a pas r\u{e9}pondu.", Some("server_silent")),
        ] {
            assert!(matches!(refused(words, code), Error::Silent(said) if said == words));
        }
        assert!(matches!(
            refused("the server is full", None),
            Error::Refused(words) if words == "the server is full"
        ));
    }

    #[test]
    fn a_switch_answer_is_none_or_a_server_and_a_way() {
        let none: SwitchAnswer =
            serde_json::from_value(serde_json::json!({"switch": null})).unwrap();
        assert!(none.switch.is_none());
        let leave: SwitchAnswer = serde_json::from_value(
            serde_json::json!({"switch": null, "leave": {"id": 7, "way": "restart"}}),
        )
        .unwrap();
        assert!(leave.switch.is_none());
        let restart = LeaveTo {
            id: 7,
            way: SwitchWay::Restart,
        };
        assert_eq!(leave.leave, Some(restart));
        let to: SwitchAnswer = serde_json::from_value(serde_json::json!({"switch": {
            "id": 7, "address": "203.0.113.4:46060", "world": "ab".repeat(16), "name": "B",
            "telemetry": false, "proximity_voice": true, "way": "in-place"
        }}))
        .unwrap();
        let to = to.switch.unwrap();
        assert_eq!(to.id, 7);
        assert_eq!(to.way, SwitchWay::InPlace);
        assert!(!to.telemetry && to.proximity_voice);
        let restart: SwitchTo = serde_json::from_value(serde_json::json!({
            "id": 8, "address": "203.0.113.4:46060", "name": "B", "way": "restart"
        }))
        .unwrap();
        assert_eq!(restart.way, SwitchWay::Restart);
        assert_eq!(restart.world, None);
        assert!(restart.telemetry && restart.proximity_voice);
    }

    #[test]
    fn requests_serialize_as_the_launcher_expects() {
        let join = serde_json::to_value(Request::Join {
            address: "1.2.3.4:46060".into(),
            role: "guest".into(),
            protocol: "25".into(),
        })
        .unwrap();
        assert_eq!(
            join,
            serde_json::json!({"op": "join", "address": "1.2.3.4:46060", "role": "guest",
                "protocol": "25"})
        );
        let leave = serde_json::to_value(Request::Leave {
            lease: "l1.x".into(),
        })
        .unwrap();
        assert_eq!(leave, serde_json::json!({"op": "leave", "lease": "l1.x"}));
        assert_eq!(
            serde_json::to_value(Request::Telemetry).unwrap(),
            serde_json::json!({"op": "telemetry"})
        );
        assert_eq!(
            serde_json::to_value(Request::Portal).unwrap(),
            serde_json::json!({"op": "portal"})
        );
        assert_eq!(
            serde_json::to_value(Request::TelemetryConsent).unwrap(),
            serde_json::json!({"op": "telemetry-consent"})
        );
        assert_eq!(
            serde_json::to_value(Request::VoiceSettings).unwrap(),
            serde_json::json!({"op": "voice-settings"})
        );
        assert_eq!(
            serde_json::to_value(Request::Permissions).unwrap(),
            serde_json::json!({"op": "permissions"})
        );
        assert_eq!(
            serde_json::to_value(Request::Switch {
                protocol: "25".into(),
                in_place: false,
                why: Some("streamed".into()),
                in_world: true,
                started_alone: false,
                leave_in_place: Some(false),
                leave_why: Some("off".into()),
                connection: Some(ConnectionState::Lost),
                seconds_left: Some(42),
            })
            .unwrap(),
            serde_json::json!({"op": "switch", "protocol": "25", "in_place": false,
                "why": "streamed", "in_world": true, "started_alone": false, "leave_in_place": false, "leave_why": "off",
                "connection": "lost", "seconds_left": 42})
        );
        assert_eq!(
            serde_json::to_value(Request::ServerLost {
                reason: "The connection to the server was lost.".into(),
            })
            .unwrap(),
            serde_json::json!({"op": "server-lost",
                "reason": "The connection to the server was lost."})
        );
        // In single player there is nothing to leave, and nothing is said of it.
        assert_eq!(
            serde_json::to_value(Request::Switch {
                protocol: "25".into(),
                in_place: false,
                why: Some("single-player".into()),
                in_world: false,
                started_alone: true,
                leave_in_place: None,
                leave_why: None,
                connection: None,
                seconds_left: None,
            })
            .unwrap(),
            serde_json::json!({"op": "switch", "protocol": "25", "in_place": false,
                "why": "single-player", "in_world": false, "started_alone": true})
        );
        assert_eq!(
            serde_json::to_value(Request::SwitchState {
                id: 7,
                stage: "covered".into(),
                reason: None,
            })
            .unwrap(),
            serde_json::json!({"op": "switch-state", "id": 7, "stage": "covered",
                "reason": null})
        );
        assert_eq!(
            serde_json::to_value(Request::Social {
                start: true,
                width: 2560,
                height: 1440,
            })
            .unwrap(),
            serde_json::json!({"op": "social", "start": true, "width": 2560, "height": 1440})
        );
        assert_eq!(
            serde_json::to_value(Request::SelfCheck {
                loaders: vec!["fps.dll".into(), "viper_asi.dll".into()],
                viper: vec!["viper_asi.dll".into()],
                vise: Vec::new(),
            })
            .unwrap(),
            serde_json::json!({"op": "self-check", "loaders": ["fps.dll", "viper_asi.dll"],
                "viper": ["viper_asi.dll"], "vise": []})
        );
        assert_eq!(
            serde_json::to_value(Request::Punch {
                outside: "203.0.113.4:51000".into()
            })
            .unwrap(),
            serde_json::json!({"op": "punch", "outside": "203.0.113.4:51000"})
        );
    }
}
