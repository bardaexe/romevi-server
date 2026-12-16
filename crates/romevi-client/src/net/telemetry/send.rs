// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The background thread: batches made, compressed and sent with a token the launcher gets.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::platform::launcher::{self, Link, Request};
use crate::platform::telemetry::{
    MAX_RECORDS, PLAYER, RECORDER, Record, Recorder, consent_answer, off, player_allows,
};

use super::write::{Header, batch, clock_unix_ms, parse_uuid, uuid};

/// A batch is made this often...
const BATCH_EVERY: Duration = Duration::from_secs(60);

/// ...or when it holds this many records.
pub(crate) const BATCH_RECORDS: usize = 20_000;

pub(super) const MAX_SPAN_MS: u64 = 600_000;

/// Unsent batches kept; the oldest goes first.
const KEPT_BATCHES: usize = 10;

/// Tries after the first, and the waits between them.
const BACKOFF: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];

/// A token is asked for again this long before it ends.
const RENEW_BEFORE: Duration = Duration::from_secs(300);

const CONTENT_TYPE: &str = "application/vnd.romevi.telemetry+zstd";

/// How long after asking the launcher for a token it is asked again, and how long a batch with
/// no token waits.
const TOKEN_RETRY: Duration = Duration::from_secs(60);
/// The wait when the portal is busy and does not say how long.
const DEFAULT_RETRY_AFTER: Duration = Duration::from_secs(15);
/// The most of the portal's answer read.
const MAX_ANSWER: u64 = 16 * 1024;
/// The portal's HTTP statuses: success, a token to renew, busy, off, and a batch refused.
const STATUS_SUCCESS: std::ops::RangeInclusive<u16> = 200..=299;
const STATUS_UNAUTHORIZED: u16 = 401;
const STATUS_TOO_MANY_REQUESTS: u16 = 429;
const STATUS_UNAVAILABLE: u16 = 503;
const STATUS_BAD_REQUEST: u16 = 400;
const STATUS_FORBIDDEN: u16 = 403;
const STATUS_TOO_LARGE: u16 = 413;

/// The launcher's variable with the player's choice when the game started: `0` when they turned
/// telemetry off in Settings › Privacy. Missing (an older launcher, which has no such setting):
/// allowed.
pub(crate) const PLAYER_VARIABLE: &str = "ROMEVI_TELEMETRY";

/// How often the launcher is asked whether the player still allows it (they may turn it off
/// while they play). Before a batch leaves, it is asked again.
const CONSENT_EVERY: Duration = Duration::from_secs(5);

/// The server a telemetry token names (its `srv` claim). The game only reads it, to put it in
/// the batch header; the portal checks the token.
pub(crate) fn token_server(token: &str) -> Option<[u8; 16]> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    parse_uuid(claims.get("srv")?.as_str()?)
}

/// A telemetry token from the launcher.
#[derive(serde::Deserialize)]
struct Token {
    token: String,
    expires_in: u64,
    url: String,
}

/// What the background thread sends with.
struct Sender {
    link: Link,
    counter: Arc<AtomicU64>,
    token: Option<(Token, Instant, [u8; 16])>,
    asked: Option<Instant>,
    /// The portal or the launcher said telemetry is off: nothing more this session.
    disabled: bool,
    /// When the launcher was last asked whether the player allows telemetry.
    consented: Option<Instant>,
    queue: VecDeque<(Vec<u8>, usize)>,
    retry_at: Option<Instant>,
    agent: ureq::Agent,
    logged: bool,
}

/// What a send came to.
enum Sent {
    Done,
    Renew,
    Later(Duration),
    Disabled,
    Drop(String),
}

impl Sender {
    /// Whether the player allows telemetry, asking the launcher when its last answer is older
    /// than `age`. A launcher that does not know the request (older) or does not answer leaves
    /// the last answer, or the choice the game started with, as it is.
    fn consent(&mut self, age: Duration) -> bool {
        if self.consented.is_none_or(|at| at.elapsed() >= age) {
            self.consented = Some(Instant::now());
            let counter = self.counter.fetch_add(1, Ordering::AcqRel) + 1;
            if let Some(on) = self
                .link
                .request(counter, &Request::TelemetryConsent)
                .ok()
                .as_ref()
                .and_then(consent_answer)
                && PLAYER.swap(on, Ordering::AcqRel) != on
            {
                tracing::info!(
                    "telemetry: the player turned it {} in the launcher",
                    if on { "on" } else { "off" }
                );
            }
        }
        PLAYER.load(Ordering::Acquire)
    }

    fn token(&mut self) -> Option<&(Token, Instant, [u8; 16])> {
        let fresh = self.token.as_ref().is_some_and(|(token, at, _)| {
            at.elapsed() + RENEW_BEFORE < Duration::from_secs(token.expires_in)
        });
        if !fresh && self.asked.is_none_or(|at| at.elapsed() >= TOKEN_RETRY) {
            self.asked = Some(Instant::now());
            let counter = self.counter.fetch_add(1, Ordering::AcqRel) + 1;
            match self.link.request(counter, &Request::Telemetry) {
                Ok(value) => match serde_json::from_value::<Token>(value) {
                    // The launcher's token is always for the server the game was started
                    // with: `ROMEVI_SERVER_WORLD` names it; the token's own claim otherwise.
                    Ok(token) => match crate::platform::settings::server_world()
                        .and_then(|id| parse_uuid(&id))
                        .or_else(|| token_server(&token.token))
                    {
                        Some(server) => self.token = Some((token, Instant::now(), server)),
                        None => tracing::warn!("telemetry: the token names no server"),
                    },
                    Err(_) => tracing::warn!("telemetry: the launcher's token was not understood"),
                },
                Err(launcher::Error::Disabled) => self.disabled = true,
                // Anything else (signed out, a launcher that does not know the request): the
                // next try is in a minute.
                Err(error) => tracing::debug!("telemetry: no token yet ({error})"),
            }
        }
        self.token.as_ref()
    }

    fn send(&self, body: &[u8]) -> Sent {
        let Some((token, _, _)) = &self.token else {
            return Sent::Later(TOKEN_RETRY);
        };
        let response = self
            .agent
            .post(&token.url)
            .header("authorization", &format!("Bearer {}", token.token))
            .header("content-type", CONTENT_TYPE)
            .send(body);
        let mut response = match response {
            Ok(response) => response,
            Err(_) => return Sent::Later(BACKOFF[0]),
        };
        let status = response.status().as_u16();
        let wait = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok()?.trim().parse::<u64>().ok())
            .map_or(DEFAULT_RETRY_AFTER, Duration::from_secs);
        let text = response
            .body_mut()
            .with_config()
            .limit(MAX_ANSWER)
            .read_to_string()
            .unwrap_or_default();
        match status {
            status if STATUS_SUCCESS.contains(&status) => Sent::Done,
            STATUS_UNAUTHORIZED => Sent::Renew,
            STATUS_TOO_MANY_REQUESTS => Sent::Later(wait),
            STATUS_UNAVAILABLE if text.contains("telemetry_disabled") => Sent::Disabled,
            STATUS_BAD_REQUEST | STATUS_FORBIDDEN | STATUS_TOO_LARGE => Sent::Drop(text),
            _ => Sent::Later(BACKOFF[0]),
        }
    }
}

/// Start recording and sending for a session just joined; [`Stop`] ends it with a last batch.
pub(crate) fn start(link: Link, counter: Arc<AtomicU64>) -> Stop {
    let stop = Arc::new(AtomicBool::new(false));
    let joined = Instant::now();
    // The player's choice in the launcher, before the first frame records anything.
    let player = player_allows(crate::platform::settings::text(PLAYER_VARIABLE).as_deref());
    PLAYER.store(player, Ordering::Release);
    if !player {
        tracing::info!("telemetry: off, the player turned it off in the launcher");
    }
    if let Ok(mut recorder) = RECORDER.lock() {
        *recorder = Recorder {
            since: Some(joined),
            ..Recorder::default()
        };
    }
    let header = Header {
        server: [0; 16],
        session: uuid(),
        sequence: 0,
        build: 0,
        joined_unix_ms: clock_unix_ms(),
    };
    let flag = stop.clone();
    let worker = std::thread::Builder::new()
        .name("romevi-telemetry".into())
        .spawn(move || run(link, counter, header, &flag))
        .ok();
    Stop { stop, worker }
}

/// Ends telemetry for the session when dropped (or [`Stop::finish`]ed).
pub(crate) struct Stop {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Stop {
    /// Stop recording, and let the last batch go (a bounded wait).
    pub(crate) fn finish(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for Stop {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn take_records() -> Vec<(u64, Record)> {
    RECORDER
        .lock()
        .map(|mut recorder| std::mem::take(&mut recorder.records))
        .unwrap_or_default()
}

/// How long one request to the portal may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// The thread's turn: it looks at the records, the queue and the consent this often.
const TURN_EVERY: Duration = Duration::from_secs(1);
/// The zstd level a batch is compressed at.
const COMPRESSION_LEVEL: i32 = 3;
/// Where a batch's header holds the server's id (`docs/telemetry.md`, section 2: after the
/// magic and the version).
const SERVER_ID: std::ops::Range<usize> = 8..24;

fn run(link: Link, counter: Arc<AtomicU64>, mut header: Header, stop: &AtomicBool) {
    let mut sender = sender(link, counter);
    let mut batched = Instant::now();
    loop {
        let stopping = stop.load(Ordering::Relaxed);
        let player = sender.consent(CONSENT_EVERY);
        let server = crate::platform::shared_world::current().map(|world| world.telemetry);
        if off(sender.disabled, player, server) {
            // Off for now: nothing is kept, and no token is asked for (nor kept, when the player
            // declined).
            take_records();
            sender.queue.clear();
            if !player {
                sender.token = None;
            }
            if stopping {
                return;
            }
            std::thread::sleep(TURN_EVERY);
            continue;
        }
        queue_batches(&mut sender, &mut header, stopping, &mut batched);
        send_due(&mut sender);
        if stopping {
            return;
        }
        std::thread::sleep(TURN_EVERY);
    }
}

/// The sender with its HTTP agent, before any token.
fn sender(link: Link, counter: Arc<AtomicU64>) -> Sender {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .http_status_as_error(false)
        .user_agent("romevi-client")
        .build()
        .into();
    Sender {
        link,
        counter,
        token: None,
        asked: None,
        disabled: false,
        consented: None,
        queue: VecDeque::new(),
        retry_at: None,
        agent,
        logged: false,
    }
}

/// The records made into batches when the thread stops, when they are [`BATCH_RECORDS`] or
/// every [`BATCH_EVERY`]; the oldest unsent batch goes past [`KEPT_BATCHES`].
fn queue_batches(sender: &mut Sender, header: &mut Header, stopping: bool, batched: &mut Instant) {
    let full = RECORDER
        .lock()
        .is_ok_and(|r| r.records.len() >= BATCH_RECORDS);
    if stopping || full || batched.elapsed() >= BATCH_EVERY {
        *batched = Instant::now();
        let records = take_records();
        for chunk in split(records) {
            let bytes = batch(header, &chunk);
            header.sequence = header.sequence.wrapping_add(1);
            if sender.queue.len() == KEPT_BATCHES {
                sender.queue.pop_front();
            }
            // The server's id goes in when the batch is sent (it comes with the token).
            sender.queue.push_back((bytes, 0));
        }
    }
}

/// The queued batches sent, once a wait the portal asked for is over and a token is there.
fn send_due(sender: &mut Sender) {
    if sender.retry_at.is_none_or(|at| Instant::now() >= at) {
        sender.retry_at = None;
        if let Some(server) = sender.token().map(|(_, _, server)| *server) {
            // The player may have turned it off a moment ago: asked again before anything
            // leaves.
            if !sender.queue.is_empty() && !sender.consent(Duration::ZERO) {
                sender.queue.clear();
                take_records();
            }
            while let Some((mut bytes, tries)) = sender.queue.pop_front() {
                bytes[SERVER_ID].copy_from_slice(&server);
                let Ok(body) = zstd::bulk::compress(&bytes, COMPRESSION_LEVEL) else {
                    continue;
                };
                let answer = sender.send(&body);
                if !sent(sender, answer, bytes, tries) {
                    break;
                }
            }
        }
    }
}

/// What the portal answered to one batch; whether the next may be sent now.
fn sent(sender: &mut Sender, answer: Sent, bytes: Vec<u8>, tries: usize) -> bool {
    match answer {
        Sent::Done => true,
        Sent::Renew => {
            sender.token = None;
            sender.asked = None;
            if tries < BACKOFF.len() {
                sender.queue.push_front((bytes, tries + 1));
            }
            false
        }
        Sent::Later(wait) => {
            if tries < BACKOFF.len() {
                let wait = wait.max(BACKOFF[tries]);
                sender.queue.push_front((bytes, tries + 1));
                sender.retry_at = Some(Instant::now() + wait);
            }
            false
        }
        Sent::Disabled => {
            sender.disabled = true;
            false
        }
        Sent::Drop(message) => {
            if !sender.logged {
                sender.logged = true;
                tracing::warn!("telemetry: the portal refused a batch: {message}");
            }
            true
        }
    }
}

/// Records in batches the portal takes: at most [`MAX_RECORDS`], spanning at most
/// [`MAX_SPAN_MS`].
pub(super) fn split(records: Vec<(u64, Record)>) -> Vec<Vec<(u64, Record)>> {
    let mut out: Vec<Vec<(u64, Record)>> = Vec::new();
    for record in records {
        match out.last_mut() {
            Some(last) if last.len() < MAX_RECORDS && record.0 - last[0].0 <= MAX_SPAN_MS => {
                last.push(record)
            }
            _ => out.push(vec![record]),
        }
    }
    out
}
