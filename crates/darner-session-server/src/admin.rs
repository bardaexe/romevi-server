//! Opt-in local administration. Discord identities never become player identities.
use std::{collections::{BTreeMap, VecDeque}, io::{BufRead, BufReader, Read, Write}, net::{SocketAddr, TcpListener, TcpStream}, sync::{Arc, Mutex}, thread, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use anyhow::{Context, ensure};
use hmac::{Hmac, Mac};
use serde_json::{Value, json};
use sha2::Sha256;
use crate::{Server, Shared};

const CAPACITY: usize = 512;
const MAX_FRAME: u64 = 8192;

#[derive(Default)]
pub(crate) struct Audit(Mutex<Journal>);
struct Journal { instance: String, sequence: u64, events: VecDeque<Value>, refusals: BTreeMap<(u64, &'static str), u64>, window: Instant, emitted: u32 }
impl Default for Journal {
    fn default() -> Self {
        Self { instance: format!("{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()), sequence: 0, events: VecDeque::new(), refusals: BTreeMap::new(), window: Instant::now(), emitted: 0 }
    }
}

impl Audit {
    /// Log-only refusal aggregation. Categories must be static server policy, not client strings.
    pub(crate) fn refusal(&self, category: &'static str, player: u64, detail: &str) {
        let Ok(mut journal) = self.0.lock() else { eprintln!("Admin audit unavailable"); return; };
        let key = (player, category);
        if journal.refusals.len() >= 1024 && !journal.refusals.contains_key(&key) { journal.refusals.pop_first(); }
        let counter = journal.refusals.entry(key).or_default();
        *counter = counter.saturating_add(1);
        let count = *counter;
        if !count.is_power_of_two() { return; }
        if journal.window.elapsed() >= Duration::from_secs(1) { journal.window = Instant::now(); journal.emitted = 0; }
        if journal.emitted >= 32 { return; }
        journal.emitted = journal.emitted.saturating_add(1);
        drop(journal);
        self.record(category, player, &format!("count={count} {detail}"));
    }
    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Value { self.since(0,None).unwrap() }
    /// Call only after a server authority decision, never with an unverified client verdict.
    pub(crate) fn record(&self, category: &str, player: u64, detail: &str) {
        let Ok(mut journal) = self.0.lock() else { eprintln!("Admin audit unavailable"); return; };
        journal.sequence = journal.sequence.saturating_add(1);
        let event = json!({"sequence":journal.sequence.to_string(),"time":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),"category":category.chars().take(64).collect::<String>(),"player":player.to_string(),"detail":detail.chars().take(256).collect::<String>()});
        eprintln!("AdminAudit {event}");
        if journal.events.len() == CAPACITY { journal.events.pop_front(); }
        journal.events.push_back(event);
    }
    fn since(&self, after: u64, instance: Option<&str>) -> anyhow::Result<Value> {
        let journal = self.0.lock().map_err(|_|anyhow::anyhow!("audit unavailable"))?;
        let oldest = journal.sequence.saturating_sub(u64::try_from(journal.events.len())?);
        let reset = after > journal.sequence || instance.is_some_and(|instance|instance != journal.instance);
        let events = journal.events.iter().filter(|event|reset || event["sequence"].as_str().and_then(|s|s.parse::<u64>().ok()).is_some_and(|id|id>after)).take(128).collect::<Vec<_>>();
        let cursor = events.last().and_then(|event|event["sequence"].as_str()).map(str::to_owned).unwrap_or_else(||journal.sequence.to_string());
        Ok(json!({"instance":journal.instance,"cursor":cursor,"gap":after < oldest || reset,"events":events}))
    }
}

impl Server {
    /// Disabled unless DARNER_ADMIN_LISTEN is set. Both listener and caller must be loopback.
    pub fn start_admin_bridge_from_env(&self) -> anyhow::Result<()> {
        let Some(address) = std::env::var_os("DARNER_ADMIN_LISTEN") else { return Ok(()); };
        let address: SocketAddr = address.to_str().context("invalid admin address")?.parse()?;
        ensure!(address.ip().is_loopback(), "admin bridge must bind loopback");
        let secret = std::env::var("DARNER_ADMIN_TOKEN").context("admin token missing")?;
        ensure!(secret.len() >= 32 && secret.len() <= 256, "admin token must contain 32 to 256 bytes");
        let listener = TcpListener::bind(address)?;
        let shared = Arc::downgrade(&self.shared);
        thread::Builder::new().name("leonida-admin".into()).spawn(move || {
            // One bounded request at a time: local callers cannot grow an unbounded worker pool.
            for socket in listener.incoming() {
                let Some(server) = shared.upgrade() else { break; };
                match socket {
                    Ok(socket) => if let Err(error) = serve(socket, &secret, &server) { eprintln!("Admin bridge request failed: {error}"); },
                    Err(error) => { eprintln!("Admin bridge listener failed: {error}"); break; },
                }
            }
        })?;
        Ok(())
    }
}

fn authenticated(supplied: &str, secret: &str) -> bool {
    let Ok(mut expected) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else { return false; };
    expected.update(b"leonida-admin-token-check");
    let Ok(mut actual) = Hmac::<Sha256>::new_from_slice(supplied.as_bytes()) else { return false; };
    actual.update(b"leonida-admin-token-check");
    expected.verify_slice(&actual.finalize().into_bytes()).is_ok()
}

fn serve(mut socket: TcpStream, secret: &str, server: &Shared) -> anyhow::Result<()> {
    ensure!(socket.peer_addr()?.ip().is_loopback(), "nonlocal admin caller");
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut line = String::new();
    BufReader::new((&socket).take(MAX_FRAME + 1)).read_line(&mut line)?;
    ensure!(line.len() <= usize::try_from(MAX_FRAME)? && line.ends_with('\n'), "invalid admin frame");
    let request: Value = serde_json::from_str(&line)?;
    ensure!(authenticated(request["token"].as_str().unwrap_or(""), secret), "unauthorized admin request");
    let result = execute(server, &request);
    let response = match result { Ok(value) => json!({"ok":true,"result":value}), Err(error) => json!({"ok":false,"error":error.to_string()}) };
    serde_json::to_writer(&mut socket, &response)?;
    socket.write_all(b"\n")?;
    Ok(())
}

fn execute(server: &Shared, request: &Value) -> anyhow::Result<Value> {
    let action = request["action"].as_str().context("missing action")?;
    match action {
        "events" => server.audit.since(request["after"].as_str().context("missing cursor")?.parse()?, request["instance"].as_str()),
        "status" => {
            let lobby = server.lobby.lock().map_err(|_|anyhow::anyhow!("session unavailable"))?;
            let players = lobby.players.values().filter_map(|player| {
                let seat = lobby.seats.get(&player.id)?;
                if seat.left.is_some() { return None; }
                Some(json!({"id":player.id.get().to_string(),"name":player.name,"motion_refused":seat.motion.refused}))
            }).collect::<Vec<_>>();
            Ok(json!({"players":players,"capacity":server.capacity}))
        },
        "kick" | "ban" | "unban" => {
            let actor = request["actor"].as_str().context("missing audit actor")?;
            ensure!(!actor.is_empty() && actor.len() <= 32 && actor.bytes().all(|b|b.is_ascii_digit()), "invalid actor");
            let target = request["target"].as_str().context("missing target")?.parse::<u64>()?;
            ensure!(target != 0, "invalid target");
            let reason = request["reason"].as_str().unwrap_or("");
            ensure!(reason.len() <= 256 && !reason.chars().any(char::is_control), "invalid reason");
            ensure!(action == "unban" || !reason.trim().is_empty(), "reason required");
            let line = if action == "unban" { format!("unban {target}") } else { format!("{action} {target} {reason}") };
            let connections = server.lobby.lock().map_err(|_|anyhow::anyhow!("session unavailable"))?.seats.iter().filter(|(_,seat)|seat.left.is_none()).map(|(id,seat)|(id.get(),seat.connection)).collect();
            let command = crate::moderation::parse(&line, 0, &connections).context("unsupported action")?.map_err(anyhow::Error::msg)?;
            server.audit.record("admin_request", target, &format!("discord:{actor} {action}"));
            let result = server.moderate(command);
            server.audit.record(if result.is_ok() {"admin_applied"} else {"admin_failed"}, target, &format!("discord:{actor} {action}"));
            Ok(json!({"message":result?}))
        },
        _ => anyhow::bail!("unsupported action"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_wrong_secret() {
        // Given a configured token; when the caller uses another token; then authentication fails.
        assert!(!authenticated("wrong", "configured-token"));
        assert!(authenticated("configured-token", "configured-token"));
    }
    #[test]
    fn repeated_refusals_are_aggregated_without_enforcement() {
        // Given repeated server refusals from one player.
        let audit = Audit::default();
        for _ in 0..100 { audit.refusal("motion_refused", 1, "heuristic observation"); }
        // When observing audit output, then only logarithmic milestones are emitted.
        assert_eq!(audit.snapshot()["events"].as_array().unwrap().len(), 7);
    }
    #[test]
    fn bounded_journal_reports_lost_events() {
        // Given more events than the queue capacity.
        let audit = Audit::default();
        for _ in 0..600 { audit.record("motion_refused", 1, "heuristic only"); }
        // When an old reader polls, then loss is explicit and the response is bounded.
        let response = audit.since(0, None).unwrap();
        assert_eq!(response["gap"], true);
        assert_eq!(response["events"].as_array().unwrap().len(), 128);
    }
    #[test]
    fn cursor_does_not_skip_the_next_batch() {
        // Given a history larger than one response.
        let audit = Audit::default();
        for _ in 0..200 { audit.record("join", 1, "connected"); }
        // When the reader advances to the returned cursor, then the remaining events are delivered.
        let first = audit.since(0, None).unwrap();
        let second = audit.since(first["cursor"].as_str().unwrap().parse().unwrap(), first["instance"].as_str()).unwrap();
        assert_eq!(second["events"].as_array().unwrap().len(), 72);
        assert_eq!(second["events"][0]["sequence"], "129");
    }
    #[test]
    fn old_cursor_after_restart_reports_gap_and_new_events() {
        // Given an old process cursor and a fresh journal.
        let audit = Audit::default(); audit.record("join", 1, "connected");
        // When polling with the old cursor, then the new event is visible with an explicit restart gap.
        let response = audit.since(100, None).unwrap();
        assert_eq!(response["gap"], true);
        assert_eq!(response["events"][0]["sequence"], "1");
    }
    #[test]
    fn changed_instance_replays_even_when_new_sequence_is_higher() {
        // Given a restarted server with more events than the previous cursor.
        let audit = Audit::default();
        for _ in 0..5 { audit.record("join", 1, "connected"); }
        // When an old instance resumes, then sequence comparison does not hide early new events.
        let response = audit.since(2, Some("previous-process")).unwrap();
        assert_eq!(response["gap"], true);
        assert_eq!(response["events"][0]["sequence"], "1");
    }
    fn fixture() -> Server {
        Server::bind(crate::ServerOptions { listen: "127.0.0.1:0".parse().unwrap(), mode: darner_session::Mode::Story, capacity: 2, host_key: "fixture-host-key-123".into(), guest_key: "fixture-guest-key-123".into(), missions: crate::MissionTable::default() }).unwrap()
    }
    #[test]
    fn local_socket_returns_status_after_authentication() {
        // Given a real server and an ephemeral local bridge socket.
        let server = fixture();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || { let (socket, _) = listener.accept().unwrap(); serve(socket, "fixture-secret", &server.shared) });
        // When an authenticated status frame crosses the socket.
        let mut client = TcpStream::connect(address).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        client.write_all(b"{\"token\":\"fixture-secret\",\"action\":\"status\"}\n").unwrap();
        let mut response = String::new(); BufReader::new(client).read_line(&mut response).unwrap();
        // Then the live server reports its capacity and no players.
        let response: Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["ok"], true); assert_eq!(response["result"]["capacity"], 2);
        assert!(worker.join().unwrap().is_ok());
    }
    #[test]
    fn local_socket_rejects_bad_token_before_moderation() {
        // Given a real server bridge socket and a bad credential.
        let server = fixture();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let worker = thread::spawn(move || { let (socket, _) = listener.accept().unwrap(); serve(socket, "fixture-secret", &server.shared) });
        // When an unauthorized removal request arrives, then it fails authentication.
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"{\"token\":\"wrong\",\"action\":\"ban\",\"target\":\"1\"}\n").unwrap();
        assert!(worker.join().unwrap().unwrap_err().to_string().contains("unauthorized"));
    }
}
