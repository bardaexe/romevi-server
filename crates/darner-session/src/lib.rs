//! Darner's private session protocol. It has no access to the title's saves.
//!
//! This crate is the client side only: the message types, their wire format
//! (`Wire`, the `parse`/`write` functions, `parse_snapshot`), the client's
//! `Connection` and the title-side exchange in `game`. The client reports
//! what its title observes and applies what the server decides; it holds no
//! co-op rule of its own. The dedicated server and every rule it applies
//! live in `darner-session-server`, which depends on this crate and is meant
//! to move to a private repository; nothing here depends on it. The format
//! functions are public so that the server can use them, and they apply no
//! rules beyond checking that a frame is well formed.

use std::{
    io::{self, BufRead, BufReader, Write},
    net::{SocketAddr, TcpStream},
    str::FromStr,
    time::{Duration, Instant},
};

pub mod game;
pub mod resource;

mod inspect;
pub use inspect::inspect;

mod control;
pub use control::Control;
mod motion;
pub use motion::{
    action, Action, Combat, Gait, Hostile, Motion, Ride, Transform, DRIVER, MAX_HOSTILES,
    MAX_HOSTILES_SHOWN, MAX_SEAT, MAX_WANTED,
};
mod fight;
pub use fight::{Hit, MAX_HIT, MAX_HITS, MAX_WOUNDS, Wound, write_police_by};
mod story;
pub use story::{StoryCast, StoryCharacter, StoryState};

pub const DEFAULT_ADDRESS: &str = "127.0.0.1:46060";
/// The session protocol. The client reports what its title observes and
/// applies what the server decides; it makes no co-op decision itself.
///
/// - `JOIN 5 <role> <name> <key>`, answered `JOINED <id> <token>`; `RESUME 5
///   <token>` takes the same seat back after a dropped connection.
/// - `POLL`, and `SYNC <epoch> <motion>` with the local avatar's motion; both
///   are answered with `STATE`, the lobby as the server decided it.
/// - `LOADED <epoch>`: the title has loaded that world. Until it has, the
///   server sends this client no other player's motion and ignores its own.
/// - `OBSERVE <seq> <jason|lucia|->` (Story host): the protagonist it
///   controls.
/// - `PROGRESS <mission> <checkpoint>` (Story host): the checkpoint its title
///   is at.
/// - `INSPECT 5 <guest key>`: read the roster without taking a seat.
///
/// Protocol 4, in which the host's client decided the Story cast and
/// published it with `STORY`, is gone from both ends; a server or client of
/// another version answers `ERROR version`, and the client never falls back.
/// Protocol 6 adds each role's character to the Story part of `STATE`, so
/// the client no longer maps the cast to characters itself. Protocol 7 adds
/// velocity, gait and action flags to the pose.
///
/// Protocol 8 adds the world around the players:
///
/// - two more pose fields, the vehicle the player sits in ([`Ride`]) and
///   their fighting state ([`Combat`]: wanted level, weapon, health, aim);
/// - `NEARBY <epoch> <count> <hostile>...`: up to [`MAX_HOSTILES`] people
///   who fight the reporting player in its own world (police, attackers),
///   answered `OK`. The server keeps them briefly, refuses those far from
///   the reporter, and sends each member the nearest [`MAX_HOSTILES_SHOWN`]
///   of other players' within its interest, as `!<owner>:<hostile>` tokens
///   after the players in `STATE`;
/// - frames of up to 8 KiB, for those.
///
/// Protocol 9 makes the server the judge of fights between the worlds:
///
/// - `HITS <epoch> <count> <hit>...`: up to [`MAX_HITS`] hits the game saw
///   ([`Hit`]), answered `OK`. The server decides what each one does.
/// - The server keeps every player's health and wanted level and writes them
///   into the [`Combat`] of each pose it sends; a game applies its own.
/// - After the players, `STATE` may carry ` ^<id>` (player `id`'s game runs
///   the police around the viewer, whose game keeps none of its own) and
///   ` *<id>:<amount>` wounds ([`Wound`]) for the viewer's own hostiles,
///   each sent once; then the `!` hostiles.
/// Protocol 10 adds `RESOURCES`, `FILES`, `FETCH`/`CHUNK` and `EVENT`/`OK`.
/// Client/shared files are hashed with BLAKE3; server scripts stay private.
/// `STATE` appends bounded `~<base64 JSON event>` tokens, oldest first.
/// This remains TCP request/answer; shared-world push transport is separate.
pub const VERSION: &str = "10";
pub mod shared_world;
pub mod datagram;
pub mod discovery;
pub const FRAME_LIMIT: usize = 8192;
pub const MAX_PLAYERS: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Story,
    FreeRoam,
}

impl Mode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Story => "story",
            Self::FreeRoam => "free-roam",
        }
    }
}

impl FromStr for Mode {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "story" => Ok(Self::Story),
            "free-roam" => Ok(Self::FreeRoam),
            _ => Err(Error::BadFrame),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Guest,
}

impl Role {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Guest => "guest",
        }
    }
}

impl FromStr for Role {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "host" => Ok(Self::Host),
            "guest" => Ok(Self::Guest),
            _ => Err(Error::BadFrame),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlayerId(u64);

impl PlayerId {
    /// Player IDs are issued by the server; clients only read them.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
    pub const fn get(self) -> u64 { self.0 }
}

impl std::fmt::Display for PlayerId {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}", self.0)
    }
}

/// Title-defined identifiers. The server does not read or distribute save files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryCheckpoint {
    pub mission: u32,
    pub checkpoint: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    pub id: PlayerId,
    pub role: Role,
    pub name: String,
    pub motion: Option<Motion>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub mode: Mode,
    pub revision: u64,
    pub world_epoch: u64,
    pub capacity: usize,
    pub story: Option<StoryState>,
    pub players: Vec<Player>,
    /// Other players' hostiles near this member, as the server chose them.
    pub hostiles: Vec<Seen>,
    /// The player whose game runs the police around this member, when that
    /// is not this member's own game.
    pub police_by: Option<PlayerId>,
    /// Damage the server orders on this member's own hostiles.
    pub wounds: Vec<Wound>,
    pub events: Vec<resource::Event>,
}

/// A hostile of another player's world, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub owner: PlayerId,
    pub hostile: Hostile,
}

impl Seen {
    /// The `STATE` token: `!<owner>:<hostile>`.
    pub fn write(self, output: &mut String) -> Result<(), Error> {
        use std::fmt::Write as _;
        write!(output, " !{}:", self.owner).map_err(|_| Error::BadFrame)?;
        self.hostile.write(output)
    }

    fn parse(token: &str) -> Result<Self, Error> {
        let (owner, hostile) = token.strip_prefix('!').and_then(|t| t.split_once(':')).ok_or(Error::BadFrame)?;
        Ok(Self { owner: PlayerId(parse_field(Some(owner))?), hostile: Hostile::parse(hostile)? })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("invalid session message")]
    BadFrame,
    #[error("incompatible session protocol")]
    Version,
    #[error("invalid player name (1–20 letters, digits, hyphens or underscores)")]
    Name,
    #[error("invalid session key")]
    Key,
    #[error("Keep launcher open to play online.")]
    Launcher,
    #[error("You were removed from this server by an administrator.")]
    Kicked,
    #[error("This account is banned from this server.")]
    Banned,
    #[error("a story host is already connected")]
    HostPresent,
    #[error("the lobby is full")]
    Full,
    #[error("only the story host can publish story progress")]
    HostOnly,
    #[error("this lobby is running in free-roam mode")]
    WrongMode,
    #[error("the server did not accept this story progress")]
    Progress,
    #[error("the sign-in ticket is not valid or has expired")]
    Ticket,
    #[error("script event rate exceeded")]
    Rate,
    #[error("script resource is unavailable")]
    Resource,
}

impl Error {
    /// The word sent after `ERROR` on the wire.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Io(_) | Self::BadFrame => "frame",
            Self::Version => "version",
            Self::Name => "name",
            Self::Key => "key",
            Self::Launcher => "launcher",
            Self::Kicked => "kicked",
            Self::Banned => "banned",
            Self::HostPresent => "host-present",
            Self::Full => "full",
            Self::HostOnly => "host-only",
            Self::WrongMode => "wrong-mode",
            Self::Progress => "progress",
            Self::Ticket => "ticket",
            Self::Rate => "rate",
            Self::Resource => "resource",
        }
    }

    /// Read the word after `ERROR`. An unknown code reads as a bad frame.
    pub fn from_code(value: &str) -> Self {
        match value {
            "version" => Self::Version,
            "name" => Self::Name,
            "key" => Self::Key,
            "launcher" => Self::Launcher,
            "kicked" => Self::Kicked,
            "banned" => Self::Banned,
            "host-present" => Self::HostPresent,
            "full" => Self::Full,
            "host-only" => Self::HostOnly,
            "wrong-mode" => Self::WrongMode,
            "progress" => Self::Progress,
            "ticket" => Self::Ticket,
            "rate" => Self::Rate,
            "resource" => Self::Resource,
            _ => Self::BadFrame,
        }
    }
}

fn word(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

/// 1 to 20 ASCII letters, digits, hyphens or underscores.
pub fn validate_name(value: &str) -> Result<(), Error> {
    if word(value, 20) {
        Ok(())
    } else {
        Err(Error::Name)
    }
}

/// A launcher sign-in ticket (`t1.<id>.<expiry>.<mac>`): letters, digits and
/// dots, at most 128. The server checks what it says.
pub fn validate_ticket(value: &str) -> Result<(), Error> {
    if !value.is_empty() && value.len() <= 128 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.') {
        Ok(())
    } else {
        Err(Error::Ticket)
    }
}

/// Empty (an open LAN lobby) or 16 to 64 of the characters a name allows.
pub fn validate_key(value: &str) -> Result<(), Error> {
    if value.is_empty() || (value.len() >= 16 && word(value, 64)) {
        Ok(())
    } else {
        Err(Error::Key)
    }
}

/// One TCP connection carrying newline-terminated ASCII frames of at most
/// `FRAME_LIMIT` bytes, used by both ends.
pub struct Wire(BufReader<TcpStream>);

impl Wire {
    /// Hand off a one-shot connection after reading its initial request line.
    /// Buffered input is discarded; callers must not resume the session protocol.
    pub fn into_inner(self)->TcpStream{self.0.into_inner()}
    pub fn new(socket: TcpStream) -> io::Result<Self> {
        socket.set_nodelay(true)?;
        socket.set_write_timeout(Some(FRAME_TIMEOUT))?;
        Ok(Self(BufReader::new(socket)))
    }

    pub fn read(&mut self) -> Result<String, Error> {
        let start = Instant::now();
        let mut frame = Vec::new();
        loop {
            let time_left = FRAME_TIMEOUT
                .checked_sub(start.elapsed())
                .filter(|time| !time.is_zero())
                .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))?;
            self.0
                .get_ref()
                .set_read_timeout(Some(time_left.max(Duration::from_millis(1))))?;
            let input = self.0.fill_buf()?;
            if input.is_empty() {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            let end = input.iter().position(|&b| b == b'\n');
            let chunk = end.map_or(input, |i| &input[..i]);
            if chunk.len() > FRAME_LIMIT.saturating_sub(frame.len()) || !chunk.is_ascii() {
                return Err(Error::BadFrame);
            }
            frame.extend_from_slice(chunk);
            let consumed = chunk.len() + usize::from(end.is_some());
            self.0.consume(consumed);
            if end.is_some() {
                return String::from_utf8(frame).map_err(|_| Error::BadFrame);
            }
        }
    }

    pub fn write(&mut self, frame: &str) -> Result<(), Error> {
        if frame.len() > FRAME_LIMIT || !frame.is_ascii() || frame.contains('\n') {
            return Err(Error::BadFrame);
        }
        let socket = self.0.get_mut();
        socket.write_all(frame.as_bytes())?;
        socket.write_all(b"\n")?;
        Ok(())
    }
}

pub struct Connection {
    datagrams:Option<datagram::Client>,
    wire: Wire,
    pub player_id: PlayerId,
    address: SocketAddr,
    /// The secret that takes this seat back after the connection drops,
    /// chosen by the server. Never logged or shown.
    token: String,
}

/// A session token is opaque to the client: one word of at most 64 ASCII
/// letters, digits, hyphens or underscores, sent back exactly as received.
fn check_token(value: &str) -> Result<(), Error> {
    if word(value, 64) {
        Ok(())
    } else {
        Err(Error::BadFrame)
    }
}

/// Read `JOINED <id> <token>`, or the `ERROR` sent instead.
fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => return Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
        Some("JOINED") => {}
        _ => return Err(Error::BadFrame),
    }
    let id = PlayerId(parse_field(fields.next())?);
    let token = fields.next().ok_or(Error::BadFrame)?;
    check_token(token)?;
    if fields.next().is_some() {
        return Err(Error::BadFrame);
    }
    Ok((id, token.to_owned()))
}

impl Connection {
    /// Opaque credential for an authenticated companion channel. Never log it
    /// or send it to any address other than this connection's server.
    pub fn channel_identity(&self) -> (SocketAddr, &str, &str) {
        (self.address, VERSION, &self.token)
    }
    /// Join the lobby at `address`. A server of another protocol version
    /// refuses with `Error::Version`.
    pub fn join(address: SocketAddr, role: Role, name: &str, key: &str) -> Result<Self, Error> {
        Self::join_as(address, role, name, key, None)
    }

    /// [`Connection::join`] with the launcher's sign-in ticket. A server with
    /// player profiles checks it and shows the profile's name instead of
    /// `name`; a bad or expired ticket is refused with `Error::Ticket`.
    pub fn join_as(address: SocketAddr, role: Role, name: &str, key: &str, ticket: Option<&str>) -> Result<Self, Error> {
        Self::join_with_launcher(address,role,name,key,ticket,None)
    }
    pub fn join_with_launcher(address:SocketAddr,role:Role,name:&str,key:&str,ticket:Option<&str>,launcher:Option<&str>)->Result<Self,Error>{
        validate_name(name)?;
        validate_key(key)?;
        if let Some(ticket) = ticket {
            validate_ticket(ticket)?;
        }
        let mut wire = Wire::new(TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?)?;
        let key = if key.is_empty() { "-" } else { key };
        let ticket = ticket.map(|t| format!(" {t}")).unwrap_or_default();
        let launcher=match launcher{Some(value) if value.len()==67 && value.starts_with("l1.") && value[3..].bytes().all(|byte|byte.is_ascii_hexdigit())=>format!(" {value}"),Some(_)=>return Err(Error::Launcher),None=>String::new()};
        wire.write(&format!("JOIN {VERSION} {} {name} {key}{ticket}{launcher}", role.name()))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        Ok(Self {
            datagrams:None,
            wire,
            player_id,
            address,
            token,
        })
    }

    /// Take the same seat back on a new connection after this one failed.
    /// The server keeps a dropped seat, and a host's story, for a while;
    /// after that this fails and the client must join again. The server
    /// issues a new token each time.
    pub fn resume(&mut self) -> Result<(), Error> {
        let mut wire = Wire::new(TcpStream::connect_timeout(&self.address, CONNECT_TIMEOUT)?)?;
        wire.write(&format!("RESUME {VERSION} {}", self.token))?;
        let (player_id, token) = parse_joined(&wire.read()?)?;
        if player_id != self.player_id {
            return Err(Error::BadFrame);
        }
        self.wire = wire;
        self.token = token;
        self.datagrams=None;
        Ok(())
    }

    pub fn snapshot(&mut self) -> Result<Snapshot, Error> {
        if let Some(datagrams)=self.datagrams.as_mut(){datagrams.send(datagram::MOTION,"POLL")?;}
        self.wire.write("POLL")?;
        let mut snapshot=parse_snapshot(&self.wire.read()?)?;
        if let Some(datagrams)=self.datagrams.as_mut(){datagrams.critical(&mut snapshot);}
        Ok(snapshot)
    }

    /// Submit this connection's avatar motion and receive all players' latest state.
    pub fn synchronize(&mut self, world_epoch: u64, motion: Motion) -> Result<Snapshot, Error> {
        let mut frame = format!("SYNC {world_epoch}");
        motion.write(' ', &mut frame)?;
        if let Some(mut datagrams)=self.datagrams.take(){
            if !datagrams.expired(){
                datagrams.send(datagram::MOTION,&frame)?;
                let mut snapshot=datagrams.snapshot.clone();
                datagrams.critical(&mut snapshot);
                if datagrams.reliable.elapsed()>=Duration::from_millis(250){
                    datagrams.reliable=Instant::now();self.wire.write("POLL")?;
                    let mut reliable=parse_snapshot(&self.wire.read()?)?;
                    let events=std::mem::take(&mut reliable.events);let wounds=std::mem::take(&mut reliable.wounds);
                    if reliable.world_epoch>snapshot.world_epoch||reliable.world_epoch==snapshot.world_epoch&&reliable.revision>=snapshot.revision{snapshot=reliable;}
                    snapshot.events.extend(events);snapshot.wounds.extend(wounds);
                }
                datagrams.snapshot=snapshot.clone();
                datagrams.snapshot.events.retain(|event|event.name=="leonida:world");datagrams.snapshot.wounds.clear();
                self.datagrams=Some(datagrams);return Ok(snapshot);
            }
        }
        self.wire.write(&frame)?;
        parse_snapshot(&self.wire.read()?)
    }

    /// Report which protagonist the Story host controls. The server decides
    /// the cast from this and the host's motion; send it before the motion
    /// it applies to.
    pub fn observe_control(&mut self, control: Control) -> Result<(), Error> {
        let mut frame = String::from("OBSERVE");
        control.write(&mut frame)?;
        self.wire.write(&frame)?;
        self.acknowledged()
    }

    /// Report the story checkpoint the host's title is at. The server
    /// decides what follows from it; a refusal is `Error::Progress`.
    pub fn report_progress(&mut self, checkpoint: StoryCheckpoint) -> Result<(), Error> {
        self.wire.write(&format!(
            "PROGRESS {} {}",
            checkpoint.mission, checkpoint.checkpoint
        ))?;
        self.acknowledged()
    }

    /// Report the people who fight this player near it in its own world.
    /// The server decides which of them, if any, other players are shown.
    pub fn report_nearby(&mut self, world_epoch: u64, hostiles: &[Hostile]) -> Result<(), Error> {
        let mut frame = format!("NEARBY {world_epoch} {}", hostiles.len().min(MAX_HOSTILES));
        for hostile in hostiles.iter().take(MAX_HOSTILES) {
            frame.push(' ');
            hostile.write(&mut frame)?;
        }
        self.wire.write(&frame)?;
        self.acknowledged()
    }

    /// Report hits the title saw (`HITS`); the server decides what they do.
    pub fn report_hits(&mut self, world_epoch: u64, hits: &[Hit]) -> Result<(), Error> {
        let mut frame = format!("HITS {world_epoch} {}", hits.len().min(MAX_HITS));
        for hit in hits.iter().take(MAX_HITS) {
            frame.push(' ');
            hit.write(&mut frame)?;
        }
        self.wire.write(&frame)?;
        self.acknowledged()
    }

    /// Report that the title has loaded the world of `world_epoch`. Until it
    /// has, the server sends this client no other player's motion and
    /// ignores its own.
    pub fn report_loaded(&mut self, world_epoch: u64) -> Result<(), Error> {
        self.wire.write(&format!("LOADED {world_epoch}"))?;
        self.acknowledged()
    }

    fn acknowledged(&mut self) -> Result<(), Error> {
        match self.wire.read()?.as_str() {
            "OK" => Ok(()),
            reply => reply
                .strip_prefix("ERROR ")
                .map_or(Err(Error::BadFrame), |code| Err(Error::from_code(code))),
        }
    }
}

/// Read a `STATE` frame (or the `ERROR` sent instead of one).
pub fn parse_snapshot(frame: &str) -> Result<Snapshot, Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => return Err(Error::from_code(fields.next().ok_or(Error::BadFrame)?)),
        Some("STATE") => {}
        _ => return Err(Error::BadFrame),
    }
    let mode = fields.next().ok_or(Error::BadFrame)?.parse::<Mode>()?;
    let revision = parse_field(fields.next())?;
    let world_epoch = parse_field(fields.next())?;
    let capacity = parse_field(fields.next())?;
    let story = match mode {
        Mode::Story => Some(StoryState::parse(&mut fields)?),
        Mode::FreeRoam => None,
    };
    let mut players = Vec::new();
    let mut hostiles = Vec::new();
    let mut police_by = None;
    let mut wounds = Vec::new();
    let mut events = Vec::new();
    for player in fields {
        if let Some(token) = player.strip_prefix('~') {
            if events.len() == resource::MAX_EVENTS_PER_STATE { return Err(Error::BadFrame); }
            events.push(resource::Event::parse(token)?);
            continue;
        }
        if !events.is_empty() { return Err(Error::BadFrame); }
        if player.starts_with('^') {
            let id = fight::parse_police_by(player)?;
            if police_by.is_some() || !hostiles.is_empty() || !players.iter().any(|entry: &Player| entry.id == id) {
                return Err(Error::BadFrame);
            }
            police_by = Some(id);
            continue;
        }
        if player.starts_with('*') {
            if wounds.len() == MAX_WOUNDS || !hostiles.is_empty() {
                return Err(Error::BadFrame);
            }
            wounds.push(Wound::parse(player)?);
            continue;
        }
        if player.starts_with('!') {
            let seen = Seen::parse(player)?;
            if hostiles.len() == MAX_HOSTILES_SHOWN || !players.iter().any(|entry: &Player| entry.id == seen.owner) {
                return Err(Error::BadFrame);
            }
            hostiles.push(seen);
            continue;
        }
        if !hostiles.is_empty() || police_by.is_some() || !wounds.is_empty() {
            return Err(Error::BadFrame);
        }
        let mut parts = player.split(':');
        let id = PlayerId(parse_field(parts.next())?);
        let role = parts.next().ok_or(Error::BadFrame)?.parse::<Role>()?;
        let name = parts.next().ok_or(Error::BadFrame)?;
        validate_name(name)?;
        let motion = match parts.clone().next() {
            Some(_) => Some(Motion::parse(&mut parts)?),
            None => None,
        };
        if parts.next().is_some()
            || players.len() == MAX_PLAYERS
            || players.iter().any(|entry: &Player| entry.id == id)
        {
            return Err(Error::BadFrame);
        }
        players.push(Player {
            id,
            role,
            name: name.into(),
            motion,
        });
    }
    if !(2..=MAX_PLAYERS).contains(&capacity)
        || players.len() > capacity
        || (mode == Mode::Story && capacity != 2)
    {
        return Err(Error::BadFrame);
    }
    Ok(Snapshot {
        mode,
        revision,
        world_epoch,
        capacity,
        story,
        players,
        hostiles,
        police_by,
        wounds,
        events,
    })
}

/// Parse one whitespace-separated field; a missing or bad field is a bad frame.
pub fn parse_field<T: FromStr>(field: Option<&str>) -> Result<T, Error> {
    field
        .ok_or(Error::BadFrame)?
        .parse()
        .map_err(|_| Error::BadFrame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_carries_an_opaque_token() {
        let token = "0123456789abcdef0123456789abcdef";
        let (id, issued) = parse_joined(&format!("JOINED 7 {token}")).expect("joined");
        assert_eq!((id, issued.as_str()), (PlayerId(7), token));
        assert_eq!(parse_joined("JOINED 7 Other_token-1").expect("any word").1, "Other_token-1");
        for frame in [
            "JOINED 7",
            "JOINED 7 not/a/word",
            &format!("JOINED 7 {}", "a".repeat(65)),
            &format!("JOINED 7 {token} extra"),
        ] {
            assert!(matches!(parse_joined(frame), Err(Error::BadFrame)), "{frame}");
        }
        assert!(matches!(parse_joined("ERROR full"), Err(Error::Full)));
        assert!(matches!(parse_joined("ERROR progress 4-5"), Err(Error::Progress)));
    }

    #[test]
    fn state_carries_hostiles_after_the_players_they_belong_to() {
        let hostile = Hostile { id: 12, model: 0xabc, transform: Transform::new([5.0, 6.0, 7.0], 1.0).expect("pose") };
        let mut frame = String::from("STATE free-roam 3 1 4 1:host:alpha 2:guest:beta");
        Seen { owner: PlayerId(1), hostile }.write(&mut frame).expect("ascii");
        let snapshot = parse_snapshot(&frame).expect("a valid state");
        assert_eq!(snapshot.players.len(), 2);
        assert_eq!(snapshot.hostiles, vec![Seen { owner: PlayerId(1), hostile }]);

        // A hostile of nobody listed, or a player after the hostiles, is a bad frame.
        let mut orphan = String::from("STATE free-roam 3 1 4 2:guest:beta");
        Seen { owner: PlayerId(1), hostile }.write(&mut orphan).expect("ascii");
        assert!(matches!(parse_snapshot(&orphan), Err(Error::BadFrame)));
        assert!(matches!(parse_snapshot(&format!("{frame} 3:guest:gamma")), Err(Error::BadFrame)));
        let mut many = String::from("STATE free-roam 3 1 4 1:host:alpha");
        for _ in 0..=MAX_HOSTILES_SHOWN {
            Seen { owner: PlayerId(1), hostile }.write(&mut many).expect("ascii");
        }
        assert!(matches!(parse_snapshot(&many), Err(Error::BadFrame)));
    }

    #[test]
    fn state_carries_the_police_owner_and_wounds_before_the_hostiles() {
        let hostile = Hostile { id: 12, model: 0xabc, transform: Transform::new([5.0, 6.0, 7.0], 1.0).expect("pose") };
        let mut frame = String::from("STATE free-roam 3 1 4 1:host:alpha 2:guest:beta");
        write_police_by(PlayerId(1), &mut frame).expect("ascii");
        Wound { id: 9, amount: 40 }.write(&mut frame).expect("ascii");
        Seen { owner: PlayerId(1), hostile }.write(&mut frame).expect("ascii");
        let snapshot = parse_snapshot(&frame).expect("a valid state");
        assert_eq!(snapshot.police_by, Some(PlayerId(1)));
        assert_eq!(snapshot.wounds, vec![Wound { id: 9, amount: 40 }]);
        assert_eq!(snapshot.hostiles.len(), 1);

        // The police of nobody listed, two owners, or a player after them is a bad frame.
        for bad in [
            "STATE free-roam 3 1 4 1:host:alpha ^5",
            "STATE free-roam 3 1 4 1:host:alpha ^1 ^1",
            "STATE free-roam 3 1 4 1:host:alpha ^1 2:guest:beta",
            "STATE free-roam 3 1 4 1:host:alpha *3:5 2:guest:beta",
            "STATE free-roam 3 1 4 1:host:alpha *3:0",
        ] {
            assert!(matches!(parse_snapshot(bad), Err(Error::BadFrame)), "{bad}");
        }
    }
}
