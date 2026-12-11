//! Exercise the shipped server CLI and client protocol on isolated loopback sockets.

use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use romevi_session::{
    Connection, Control, Error, Motion, Role, StoryCast, StoryCharacter, StoryCheckpoint,
    StoryState, Transform,
};

struct ServerProcess {
    child: Child,
    address: SocketAddr,
    /// A mission table file this server reads, removed with it.
    missions: Option<PathBuf>,
}

impl ServerProcess {
    fn start(mode: &str) -> Self {
        Self::launch(mode, "", "", None)
    }

    fn with_keys(mode: &str, host_key: &str, guest_key: &str) -> Self {
        Self::launch(mode, host_key, guest_key, None)
    }

    /// A Story server with the given mission table (format in the server's
    /// `progress.rs`).
    fn with_missions(name: &str, table: &str) -> Self {
        let path = std::env::temp_dir().join(format!("romevi-missions-{}-{name}.txt", std::process::id()));
        std::fs::write(&path, table).expect("write the test mission table");
        Self::launch("story", "", "", Some(path))
    }

    fn launch(mode: &str, host_key: &str, guest_key: &str, missions: Option<PathBuf>) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_romevi-server"));
        command.args(["serve", "--listen", "127.0.0.1:0", "--mode", mode]);
        if let Some(path) = &missions {
            command.arg("--missions").arg(path);
        }
        let mut child = command
            .env("ROMEVI_COOP_HOST_KEY", host_key)
            .env("ROMEVI_COOP_GUEST_KEY", guest_key)
            .stdout(Stdio::piped())
            .spawn()
            .expect("start isolated server");
        let mut banner = String::new();
        let mut stdout = BufReader::new(child.stdout.take().expect("server stdout"));
        stdout.read_line(&mut banner).expect("read listening address");
        // Keep reading what the server prints: with the pipe closed, its next line would make
        // it panic ("failed printing to stdout") and drop every connection.
        std::thread::spawn(move || std::io::copy(&mut stdout, &mut std::io::sink()));
        let address = banner.split_whitespace().find_map(|word| word.parse().ok())
            .expect("socket address in banner");
        Self { child, address, missions }
    }

    fn join(&self, role: Role, name: &str) -> Connection {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match Connection::join(self.address, role, name, "") {
                Ok(connection) => return connection,
                Err(Error::Full | Error::HostPresent) if Instant::now() < deadline => continue,
                Err(error) => panic!("join failed: {error}"),
            }
        }
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        self.child.kill().expect("stop this test's server only");
        self.child.wait().expect("reap test server");
        if let Some(path) = &self.missions {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Send a raw first line and return the server's one-line answer.
fn handshake(address: SocketAddr, request: &str) -> String {
    let mut socket = TcpStream::connect(address).expect("raw socket");
    socket.set_read_timeout(Some(Duration::from_secs(3))).expect("timeout");
    socket.write_all(request.as_bytes()).expect("handshake");
    let mut response = String::new();
    BufReader::new(socket).read_line(&mut response).expect("response");
    response.trim().to_owned()
}

#[test]
fn inspection_requires_the_guest_key_and_current_protocol() {
    // Given: an authenticated lobby with no members.
    let host_key = "host-key-12345678";
    let guest_key = "guest-key-1234567";
    let server = ServerProcess::with_keys("story", host_key, guest_key);
    let initial = romevi_session::inspect(server.address, guest_key).expect("guest credential");

    // When: clients use missing/wrong credentials or malformed handshakes.
    for key in ["", host_key, "wrong-key-1234567"] {
        assert!(matches!(romevi_session::inspect(server.address, key), Err(Error::Key)));
    }
    for (request, expected) in [
        ("INSPECT 3 guest-key-1234567\n", "ERROR version"),
        ("INSPECT 4 guest-key-1234567\n", "ERROR version"),
        ("INSPECT 5 guest-key-1234567\n", "ERROR version"),
        ("INSPECT 6 guest-key-1234567\n", "ERROR version"),
        ("INSPECT 7 guest-key-1234567\n", "ERROR version"),
        ("INSPECT 8 guest-key-1234567\n", "ERROR version"),
        ("INSPECT 9 guest-key-1234567\n", "ERROR version"),
    ] {
        assert_eq!(handshake(server.address, request), expected, "{request}");
    }
    for request in [format!("INSPECT {} guest-key-1234567 extra\n", romevi_session::VERSION), format!("INSPECT {}\n", romevi_session::VERSION)] {
        assert_eq!(handshake(server.address, &request), "ERROR frame");
    }

    // Then: accepted and rejected inspections leave the empty lobby untouched.
    assert!(initial.players.is_empty());
    assert_eq!(romevi_session::inspect(server.address, guest_key).expect("final state"), initial);
}

#[test]
fn story_cli_rejects_more_than_two_seats() {
    // Given/When: the real CLI is asked for a four-seat Story lobby.
    let output = Command::new(env!("CARGO_BIN_EXE_romevi-server"))
        .args(["serve", "--listen", "127.0.0.1:0", "--mode", "story", "--capacity", "4"])
        .env_remove("ROMEVI_COOP_HOST_KEY")
        .env_remove("ROMEVI_COOP_GUEST_KEY")
        .output().expect("invalid capacity CLI");

    // Then: it exits with an error before listening.
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
}

fn motion(sequence: u32) -> Motion {
    Motion {
        sequence,
        transform: Some(Transform::new([1.0, 2.0, 3.0], 0.0).expect("finite pose")),
    }
}

#[test]
fn story_progress_missions_and_casts_are_consistent_over_tcp() {
    // Given: the real CLI with a mission table, and two seats, even when the
    // guest arrives first.
    let server = ServerProcess::with_missions("story", "32 33 duo\n33 34 lucia-solo\n34 - duo-lucia-host\n");
    let mut guest = server.join(Role::Guest, "guest");
    let mut host = server.join(Role::Host, "host");
    let initial = host.snapshot().expect("initial state");
    assert_eq!(initial.capacity, 2);
    assert_ne!(guest.player_id, host.player_id);
    let cast = initial.story.expect("story state");
    assert_eq!(cast.character(Role::Host), Some(StoryCharacter::Jason));
    assert_eq!(cast.character(Role::Guest), Some(StoryCharacter::Jason));
    assert!(matches!(Connection::join(server.address, Role::Guest, "third", ""), Err(Error::Full)));
    guest.report_loaded(initial.world_epoch).expect("guest loaded");
    guest.synchronize(initial.world_epoch, motion(1)).expect("guest pose");
    let mark = |mission, checkpoint| StoryCheckpoint { mission, checkpoint };
    assert!(matches!(guest.report_progress(mark(32, 4)), Err(Error::HostOnly)));

    // When: the host reaches a mission that needs both protagonists.
    host.report_progress(mark(32, 4)).expect("host reports its checkpoint");
    let switched = guest.synchronize(initial.world_epoch, motion(2)).expect("old pose");

    // Then: the guest gets Lucia, and the old world's motion is gone.
    let duo = StoryState {
        cast: StoryCast::Duo,
        checkpoint: Some(mark(32, 4)),
        characters: [Some(StoryCharacter::Jason), Some(StoryCharacter::Lucia)],
    };
    assert_eq!(switched.story, Some(duo));
    assert!(switched.world_epoch > initial.world_epoch);
    assert!(switched.players.iter().all(|player| player.motion.is_none()));
    assert_eq!(duo.character(Role::Host), Some(StoryCharacter::Jason));
    assert_eq!(duo.character(Role::Guest), Some(StoryCharacter::Lucia));

    // And: a later checkpoint keeps the world, a new mission does not.
    guest.report_loaded(switched.world_epoch).expect("guest loaded the new world");
    guest.synchronize(switched.world_epoch, motion(3)).expect("new pose");
    host.report_progress(mark(32, 5)).expect("checkpoint advances");
    let same_mission = guest.snapshot().expect("same mission");
    assert_eq!(same_mission.world_epoch, switched.world_epoch);
    assert!(same_mission.players.iter().any(|player| player.motion.is_some()));
    host.report_progress(mark(33, 0)).expect("mission advances");
    let solo = guest.snapshot().expect("guest receives pending character");
    assert!(solo.world_epoch > same_mission.world_epoch);
    assert!(solo.players.iter().all(|player| player.motion.is_none()));
    let lucia_only = solo.story.expect("story");
    assert_eq!(lucia_only.cast, StoryCast::LuciaSolo);
    assert_eq!(lucia_only.character(Role::Host), Some(StoryCharacter::Lucia));
    assert_eq!(lucia_only.character(Role::Guest), None);
    host.report_progress(mark(34, 0)).expect("host switches to Lucia");
    let swapped = guest.snapshot().expect("guest receives swapped cast").story.expect("story");
    assert_eq!(swapped.character(Role::Host), Some(StoryCharacter::Lucia));
    assert_eq!(swapped.character(Role::Guest), Some(StoryCharacter::Jason));

    // And: a mission the table does not allow is refused.
    assert!(matches!(host.report_progress(mark(40, 0)), Err(Error::Progress)));
    assert_eq!(guest.snapshot().expect("unchanged").story, Some(swapped));
}

#[test]
fn free_roam_keeps_four_seats_and_motion_without_a_host() {
    // Given: a Free Roam server with only a guest.
    let server = ServerProcess::start("free-roam");
    let mut guest = server.join(Role::Guest, "guest");
    let initial = guest.snapshot().expect("initial state");

    // When: a guest sends its avatar motion and attempts a Story report.
    guest.report_loaded(initial.world_epoch).expect("loaded");
    let updated = guest.synchronize(initial.world_epoch, motion(1)).expect("pose");
    let rejected = guest.report_progress(StoryCheckpoint { mission: 1, checkpoint: 0 });

    // Then: Free Roam accepts motion without a host and has no Story cast.
    assert_eq!(updated.capacity, 4);
    assert!(updated.story.is_none());
    assert_eq!(updated.players[0].motion, Some(motion(1)));
    assert!(matches!(rejected, Err(Error::WrongMode)));
    let _second = server.join(Role::Guest, "second");
    let _third = server.join(Role::Guest, "third");
    let mut host = server.join(Role::Host, "host");
    assert_eq!(host.snapshot().expect("full Free Roam").players.len(), 4);
}

#[test]
fn server_rejects_old_protocols_and_cli_inspects_the_story_cast() {
    // Given: the real server, with a host whose mission puts Lucia on the host.
    let server = ServerProcess::with_missions("inspect", "1 - duo-lucia-host\n");
    let mut host = server.join(Role::Host, "host");
    let _guest = server.join(Role::Guest, "guest");
    host.report_progress(StoryCheckpoint { mission: 1, checkpoint: 0 })
        .expect("host keeps Lucia and the guest gets Jason");
    let initial = host.snapshot().expect("full lobby");

    // When: a protocol 3 and a protocol 4 client join, and the current CLI
    // inspects both occupied seats.
    let v3 = handshake(server.address, "JOIN 3 guest legacy -\n");
    let v4 = handshake(server.address, "JOIN 4 guest legacy -\n");
    let output = Command::new(env!("CARGO_BIN_EXE_romevi-server"))
        .args(["inspect", "--server", &server.address.to_string()])
        .env_remove("ROMEVI_COOP_GUEST_KEY")
        .output().expect("inspect CLI");

    // Then: older peers are refused and the CLI succeeds.
    assert_eq!(v3, "ERROR version");
    assert_eq!(v4, "ERROR version");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(host.snapshot().expect("unchanged full lobby"), initial);
    let output = String::from_utf8_lossy(&output.stdout);
    assert!(output.contains("host · Lucia"));
    assert!(output.contains("guest · Jason"));
}

fn motion_at(sequence: u32, x: f32) -> Motion {
    Motion {
        sequence,
        transform: Some(Transform::new([x, 0.0, 0.0], 0.0).expect("finite pose")),
    }
}

#[test]
fn server_assigns_the_story_cast_from_the_host_report() {
    // Given: the real CLI, a host and a guest.
    let server = ServerProcess::start("story");
    let mut host = server.join(Role::Host, "host");
    let mut guest = server.join(Role::Guest, "guest");
    let initial = host.snapshot().expect("initial state");
    let control = Control { sequence: 1, character: Some(StoryCharacter::Lucia) };
    assert!(matches!(guest.observe_control(control), Err(Error::HostOnly)));

    // When: the host reports Lucia, waits out the settle time, and walks two metres.
    host.observe_control(control).expect("host reports Lucia");
    host.report_loaded(initial.world_epoch).expect("host loaded the world");
    host.synchronize(initial.world_epoch, motion_at(1, 0.0)).expect("anchor pose");
    assert_eq!(guest.snapshot().expect("before settle").story, initial.story);
    std::thread::sleep(Duration::from_millis(3200));
    let decided = host.synchronize(initial.world_epoch, motion_at(2, 2.0)).expect("walk");

    // Then: the server published Lucia only and reset the world.
    let story = decided.story.expect("story state");
    assert_eq!(story.cast, StoryCast::LuciaSolo);
    assert!(decided.world_epoch > initial.world_epoch);
    assert_eq!(guest.snapshot().expect("guest view").story, Some(story));
    assert_eq!(story.character(Role::Guest), None);
}

#[test]
fn a_host_resumes_its_seat_and_story_over_tcp() {
    // Given: the real CLI, a host that reported progress, and a guest.
    let server = ServerProcess::start("story");
    let mut host = server.join(Role::Host, "host");
    let mut guest = server.join(Role::Guest, "guest");
    host.report_progress(StoryCheckpoint { mission: 32, checkpoint: 4 }).expect("progress");
    host.report_progress(StoryCheckpoint { mission: 32, checkpoint: 6 }).expect("advance");
    let before = guest.snapshot().expect("state before the drop");
    assert_eq!(
        before.story.expect("story").checkpoint,
        Some(StoryCheckpoint { mission: 32, checkpoint: 6 })
    );
    let id = host.player_id;

    // When: the host takes its seat back on a new connection.
    host.resume().expect("resume within the grace time");

    // Then: same player, same story and world; the guest never saw a reset.
    assert_eq!(host.player_id, id);
    let after = host.snapshot().expect("state after resume");
    assert_eq!(after.story, before.story);
    assert_eq!(after.world_epoch, before.world_epoch);
    assert_eq!(guest.snapshot().expect("guest view").world_epoch, before.world_epoch);
    assert!(matches!(
        Connection::join(server.address, Role::Host, "intruder", ""),
        Err(Error::HostPresent)
    ));
}
