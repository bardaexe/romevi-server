//! ROME VI's dedicated multiplayer server: seats, keys and every co-op rule.
//!
//! The client crate (`romevi-session`) only knows the wire format and
//! reports what its title observes; the decisions are made here (who may
//! host, when the world resets, which motion is accepted, the Story cast).
//! It speaks only its own protocol version (`romevi_session::VERSION`, now
//! 9); every other one is refused, the old protocol 4 (in which the host's
//! client decided the cast and published it with `STORY`) included. From
//! protocol 8 it also decides which of the people who fight a player in
//! that player's world (`NEARBY`) other players see; from protocol 9 it
//! keeps every player's health and wanted level, judges the hits the games
//! report (`HITS`) and decides whose game runs the police where players are
//! together (`fights`).
//! This crate is meant to move to its own private repository before the
//! client is published, so that a published client does not also contain
//! the server (docs/coop-server-authority.md, "Crate split"). Nothing in the
//! client may depend on it.

use std::{
    collections::BTreeMap,
    io,
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool,AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use romevi_session::{
    Control, Error, Hit, Hostile, MAX_HITS, MAX_HOSTILES, MAX_HOSTILES_SHOWN, MAX_PLAYERS, Mode,
    Motion, Player, PlayerId, Role, Seen, StoryCast, StoryCharacter, StoryCheckpoint, StoryState,
    VERSION, Wire, Wound, parse_field, validate_key, validate_name, write_police_by,
};

mod cast;
mod resources;
pub use resources::Assets;
mod voice;
mod launcher;
mod moderation;
mod admin;
mod world;
mod datagrams;
pub mod discovery;
pub mod portal;
mod updates;
pub mod config;
use cast::CastTracker;
mod fights;
use fights::{Standing, Wanted};
mod progress;
pub use progress::MissionTable;
use progress::Verdict;
mod token;
mod validate;
pub mod accounts;
pub mod auth;
pub mod names;
pub mod ticket;
use validate::MotionCheck;

const MAX_SOCKETS: usize = 64;
const MIN_REQUEST_GAP: Duration = Duration::from_millis(25);
/// How long a member's seat, and a host's story, outlive its connection. A dropped TCP connection on a 15 fps machine then no longer
/// ends the mission: the client resumes with its token within this time.
const GRACE: Duration = Duration::from_secs(20);

pub struct ServerOptions {
    pub listen: SocketAddr,
    pub mode: Mode,
    pub capacity: usize,
    pub host_key: String,
    pub guest_key: String,
    /// Server-only story knowledge (`progress`). Empty means every mission
    /// change is accepted.
    pub missions: MissionTable,
}

/// The server's own record of one seat, beside the `Player` every member sees.
struct Seat {
    datagram:Option<datagrams::Peer>,
    character_ready:bool,
    launcher:Option<String>,
    /// The secret that resumes this seat.
    token: String,
    /// Which connection holds the seat. A resume takes a new number, so the
    /// old connection, if it is still open, can no longer act for it.
    connection: u64,
    /// When the connection dropped; the seat is freed after `GRACE`.
    left: Option<Instant>,
    /// The world epoch this member's title last reported loaded.
    loaded: Option<u64>,
    motion: MotionCheck,
    /// The hostiles this member last reported near it (`NEARBY`), as the
    /// server accepted them, and when.
    nearby: Vec<Hostile>,
    nearby_at: Option<Instant>,
    /// The player's health and wanted level as the server keeps them.
    standing: Standing,
    /// The player profile (Discord account id) a sign-in ticket proved,
    /// when the member joined with one.
    #[allow(dead_code)]
    profile: Option<u64>,
}

struct Lobby {
    players: BTreeMap<PlayerId, Player>,
    seats: BTreeMap<PlayerId, Seat>,
    story: Option<StoryState>,
    next_id: u64,
    next_connection: u64,
    revision: u64,
    world_epoch: u64,
    /// The Story cast decision, from the host's reports.
    cast: CastTracker,
    /// The mission table forced the current cast; play cannot change it
    /// until the next mission.
    forced_cast: bool,
}

pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

struct Shared {
    audit:admin::Audit,
    downloads:std::sync::OnceLock<updates::Paths>,
    directory:std::sync::OnceLock<Mutex<discovery::Listings>>,
    public_name:std::sync::OnceLock<String>,
    account_only:AtomicBool,
    story_hosts:std::sync::OnceLock<std::collections::BTreeSet<u64>>,
    datagram_port:std::sync::OnceLock<u16>,
    world:std::sync::OnceLock<world::Service>,
    require_launcher:AtomicBool,
    launchers:launcher::Registry,
    removals:moderation::Pending,
    mode: Mode,
    capacity: usize,
    host_key: String,
    guest_key: String,
    missions: MissionTable,
    open_sockets: AtomicUsize,
    lobby: Mutex<Lobby>,
    /// Profiles and launcher sign-in (`--accounts`); none without it.
    accounts: std::sync::OnceLock<auth::Auth>,
    resources: std::sync::OnceLock<resources::Service>,
    voice: std::sync::OnceLock<Mutex<voice::Relay>>,
}

impl Server {
    pub fn bind(options: ServerOptions) -> io::Result<Self> {
        Self::bind_access(options,None)
    }
    /// Account-backed access has no shared player password. An empty host list
    /// allows any verified account to host Story; a nonempty list restricts it.
    /// Roleplay has no player host.
    pub fn bind_accounts(mut options:ServerOptions,story_hosts:&[u64])->io::Result<Self>{
        options.host_key.clear();options.guest_key.clear();
        Self::bind_access(options,Some(story_hosts))
    }
    fn bind_access(options:ServerOptions,story_hosts:Option<&[u64]>)->io::Result<Self>{
        if !(2..=MAX_PLAYERS).contains(&options.capacity) {
            return Err(invalid("capacity must be between 2 and 8"));
        }
        if options.mode == Mode::Story && options.capacity != 2 {
            return Err(invalid("Story Co-op has one host and one guest"));
        }
        validate_key(&options.host_key).map_err(|_| invalid("invalid host key"))?;
        validate_key(&options.guest_key).map_err(|_| invalid("invalid guest key"))?;
        let unsafe_lan_keys = options.host_key.is_empty() || options.guest_key.is_empty();
        let same_keys = !options.host_key.is_empty() && options.host_key == options.guest_key;
        if same_keys || (story_hosts.is_none()&&!options.listen.ip().to_canonical().is_loopback() && unsafe_lan_keys) {
            return Err(invalid(
                "use separate host and guest keys of 16 to 64 characters",
            ));
        }
        let listener = TcpListener::bind(options.listen)?;
        let shared = Shared {
            audit:admin::Audit::default(),
            downloads:std::sync::OnceLock::new(),
            directory:std::sync::OnceLock::new(),
            public_name:std::sync::OnceLock::new(),
            account_only:AtomicBool::new(story_hosts.is_some()),
            story_hosts:story_hosts.map(|profiles|std::sync::OnceLock::from(profiles.iter().copied().collect::<std::collections::BTreeSet<_>>())).unwrap_or_default(),
            datagram_port:std::sync::OnceLock::new(),
            world:std::sync::OnceLock::new(),
            require_launcher:AtomicBool::new(story_hosts.is_some()),
            launchers:launcher::Registry::default(),
            removals:moderation::Pending::default(),
            mode: options.mode,
            capacity: options.capacity,
            host_key: options.host_key,
            guest_key: options.guest_key,
            missions: options.missions,
            open_sockets: AtomicUsize::new(0),
            accounts: std::sync::OnceLock::new(),
            resources: std::sync::OnceLock::new(),
            voice: std::sync::OnceLock::new(),
            lobby: Mutex::new(Lobby {
                players: BTreeMap::new(),
                seats: BTreeMap::new(),
                story: (options.mode == Mode::Story).then(StoryState::default),
                next_id: 1,
                next_connection: 1,
                revision: 0,
                world_epoch: 0,
                cast: CastTracker::default(),
                forced_cast: false,
            }),
        };
        Ok(Self {
            listener,
            shared: Arc::new(shared),
        })
    }

    /// Keep profiles and answer the launcher's `AUTH` sign-in.
    pub fn set_accounts(&self, accounts: auth::Auth) {
        let _ = self.shared.accounts.set(accounts);
    }
    pub fn require_launcher(&self){self.shared.require_launcher.store(true,Ordering::Release);}
    pub fn set_world(&self,path:&std::path::Path,weather:Option<u32>)->anyhow::Result<()>{
        anyhow::ensure!(self.shared.mode==Mode::FreeRoam,"shared world is only available in Roleplay");
        self.shared.world.set(world::Service::open(path,weather)?).map_err(|_|anyhow::anyhow!("shared world already configured"))
    }
    pub fn set_population(&self,path:&std::path::Path)->anyhow::Result<()>{self.shared.world.get().ok_or_else(||anyhow::anyhow!("configure Roleplay world before population"))?.population(path)}

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    pub fn run(self) -> io::Result<()> {
        if self.shared.account_only.load(Ordering::Acquire)&&self.shared.accounts.get().is_none(){return Err(invalid("account access requires a configured accounts database"));}
        for incoming in self.listener.incoming() {
            let socket = match incoming {
                Ok(socket) => socket,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            let old = self.shared.open_sockets.fetch_add(1, Ordering::Relaxed);
            let slot = SocketSlot(Arc::clone(&self.shared));
            if old >= MAX_SOCKETS {
                continue;
            }
            if let Err(error) = thread::Builder::new().name("romevi-session-peer".into()).spawn(move || {
                let result = slot.serve(socket);
                if let Err(error) = result
                    && !matches!(&error, Error::Io(io) if matches!(io.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::TimedOut | io::ErrorKind::ConnectionReset))
                {
                    eprintln!("Peer disconnected: {error}");
                }
            }) {
                eprintln!("Could not start peer worker: {error}");
            }
        }
        Ok(())
    }
}

struct SocketSlot(Arc<Shared>);

impl SocketSlot {
    fn serve(&self, socket: TcpStream) -> Result<(), Error> {
        self.0.serve(socket)
    }
}

impl Drop for SocketSlot {
    fn drop(&mut self) {
        self.0.open_sockets.fetch_sub(1, Ordering::Relaxed);
    }
}

struct Member<'a> {
    server: &'a Shared,
    id: PlayerId,
    role: Role,
    connection: u64,
}
struct Requester {id:PlayerId,role:Role,connection:u64}

impl Drop for Member<'_> {
    fn drop(&mut self) {
        let mut lobby = self.server.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.server.removals.forget(self.connection);
        if self.server.require_launcher.load(Ordering::Acquire) && lobby.seats.get(&self.id).is_some_and(|seat|seat.connection==self.connection && !seat.launcher.as_deref().is_some_and(|lease|self.server.launchers.valid(lease,self.role,seat.profile))) {
            self.server.audit.record("player_left",self.id.get(),"launcher session closed");
            lobby.remove(self.id,self.server.mode);
            let players=self.server.world_players(&lobby);drop(lobby);
            if let Some(world)=self.server.world.get(){world.disconnect(self.id.get(),&players);}return;
        }
        let Some(seat) = lobby.seats.get_mut(&self.id) else {
            return;
        };
        if seat.connection != self.connection {
            // Resumed on another connection, which now holds the seat.
            return;
        }
        // Keep the seat, and a host's story, for `GRACE`.
        seat.left = Some(Instant::now());
        seat.connection = 0;
        self.server.audit.record("player_left",self.id.get(),"connection closed; reconnect grace started");
        if let Some(player) = lobby.players.get_mut(&self.id) {
            player.motion = None;
        }
        if let Some(seat) = lobby.seats.get_mut(&self.id) {
            seat.nearby.clear();
        }
        lobby.revision = lobby.revision.saturating_add(1);
        let players=self.server.world_players(&lobby);drop(lobby);
        if let Some(world)=self.server.world.get(){world.disconnect(self.id.get(),&players);}
    }
}

impl Shared {
    fn requires_character(&self)->bool{self.mode==Mode::FreeRoam&&(self.account_only.load(Ordering::Acquire)||self.resources.get().is_some())}
    fn expire_lobby(&self,lobby:&mut Lobby){
        lobby.expire(Instant::now(),self.mode);
        if self.require_launcher.load(Ordering::Acquire){let revoked=lobby.seats.iter().filter_map(|(id,seat)|{let role=lobby.players.get(id)?.role;(!seat.launcher.as_deref().is_some_and(|lease|self.launchers.valid(lease,role,seat.profile))).then_some(*id)}).collect::<Vec<_>>();for id in revoked{lobby.remove(id,self.mode);}}
    }
    fn world_players(&self,lobby:&Lobby)->Vec<(u64,[f32;3])>{
        lobby.players.values().filter_map(|player|{
            let seat=lobby.seats.get(&player.id)?;
            if seat.left.is_some()||seat.connection==0||seat.loaded!=Some(lobby.world_epoch)||(self.requires_character()&&!seat.character_ready){return None;}
            if self.require_launcher.load(Ordering::Acquire)&&!seat.launcher.as_deref().is_some_and(|lease|self.launchers.valid(lease,player.role,seat.profile)){return None;}
            Some((player.id.get(),player.motion?.transform?.position()))
        }).collect()
    }
    fn serve(&self, socket: TcpStream) -> Result<(), Error> {
        let peer_address=socket.peer_addr()?;let peer=peer_address.ip();
        let mut wire = Wire::new(socket)?;
        let hello = wire.read()?;
        if matches!(hello.split_whitespace().next(),Some("GET"|"HEAD")){let mut socket=wire.into_inner();return match self.downloads.get(){Some(paths)=>paths.answer(socket,&hello),None=>updates::status(&mut socket,"404 Not Found")}.map_err(Error::from);}
        if matches!(hello.split_whitespace().next(),Some("BROWSE"|"ANNOUNCE")){if let Some(directory)=self.directory.get(){return discovery::answer_wire(wire,peer_address,&hello,directory,false);}return wire.write("ERROR discovery-off");}
        if hello=="PUBLIC 1"{return wire.write(&format!("SERVER 1 {}",romevi_session::discovery::encode(&self.public_info()?)?));}
        if hello.split_whitespace().next()==Some("ACCOUNT"){return wire.write(&self.accounts.get().map_or_else(||"ERROR accounts-off".into(),|accounts|accounts.account_answer(&hello,peer)));}
        if matches!(hello.split_whitespace().next(),Some("GRANT"|"REDEEM")){return wire.write(&self.accounts.get().map_or_else(||"ERROR accounts-off".into(),|accounts|accounts.delegation_answer(&hello)));}
        if hello.split_whitespace().next()==Some("LAUNCHER"){return self.serve_launcher(wire,&hello);}
        if hello.split_whitespace().next() == Some("VOICEJOIN") {
            return self.serve_voice(wire, &hello);
        }
        if hello.split_whitespace().next() == Some("INSPECT") {
            let response = authenticate(&hello, &self.guest_key)
                .and_then(|()| self.state(None))
                .unwrap_or_else(|error| format!("ERROR {}", error.code()));
            return wire.write(&response);
        }
        if hello.split_whitespace().next() == Some("AUTH") {
            let response = self.accounts.get().map_or_else(|| "ERROR accounts-off".to_owned(), |accounts| accounts.answer(&hello));
            return wire.write(&response);
        }
        let joined = if hello.split_whitespace().next() == Some("RESUME") {
            self.resume(&hello)
        } else {
            self.join(&hello)
        };
        let (member, token) = match joined {
            Ok(joined) => joined,
            Err(error) => return wire.write(&format!("ERROR {}", error.code())),
        };
        if let Some(seat)=self.lobby.lock().map_err(|_|Error::BadFrame)?.seats.get_mut(&member.id).filter(|seat|seat.connection==member.connection){seat.datagram=Some(datagrams::Peer::new(peer));}
        wire.write(&format!("JOINED {} {token}", member.id))?;
        let mut last_request = Instant::now();
        loop {
            let frame = wire.read()?;
            if let Some(error)=self.removals.take(member.connection) {
                wire.write(&format!("ERROR {}",error.code()))?;
                return Ok(());
            }
            if let Some(wait) = MIN_REQUEST_GAP.checked_sub(last_request.elapsed()) {
                thread::sleep(wait);
            }
            last_request = Instant::now();
            if self.require_launcher.load(Ordering::Acquire) {
                let lobby=self.lobby.lock().map_err(|_|Error::Launcher)?;
                if !lobby.seats.get(&member.id).is_some_and(|seat|seat.launcher.as_deref().is_some_and(|lease|self.launchers.valid(lease,member.role,seat.profile))){wire.write("ERROR launcher")?;return Ok(());}
            }
            if !self.holds_seat(&member) {
                // The member resumed on another connection, which now acts
                // for the seat; this one stops answering.
                return Ok(());
            }
            match self.request(&member, &frame) {
                Ok(response) => {
                    let response = if response.starts_with("STATE ") {
                        match self.resources.get() {
                            Some(service) => service.append(member.id, response)?,
                            None => response,
                        }
                    } else { response };
                    wire.write(&response)?;
                },
                Err(error) => wire.write(&format!("ERROR {}", error.code()))?,
            }
        }
    }

    /// What a sign-in ticket proves: the profile id and its name. No ticket,
    /// or a server without player profiles, proves nothing; a ticket that
    /// does not check out is refused.
    fn signed_in(&self, ticket: Option<&str>) -> Result<Option<(u64, String)>, Error> {
        let (Some(ticket), Some(accounts)) = (ticket, self.accounts.get()) else {
            return Ok(None);
        };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let store = accounts.store();
        let id = store.ticket_key().map_err(|_| Error::Ticket)?.check(ticket, now).map_err(|_| Error::Ticket)?;
        let profile = store.profile(id).map_err(|_| Error::Ticket)?.ok_or(Error::Ticket)?;
        if store.is_banned(id).map_err(|_|Error::Ticket)? { return Err(Error::Banned); }
        Ok(Some((id, profile.name)))
    }

    /// `JOIN <version> <role> <name> <key> [ticket]`. Every other version is
    /// refused with `ERROR version`. With a ticket from the launcher's
    /// sign-in, the profile's name is shown instead of `name`.
    fn join(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let mut fields = frame.split_whitespace();
        if fields.next() != Some("JOIN") {
            return Err(Error::BadFrame);
        }
        if fields.next() != Some(VERSION) {
            return Err(Error::Version);
        }
        let role = fields.next().ok_or(Error::BadFrame)?.parse::<Role>()?;
        let name = fields.next().ok_or(Error::BadFrame)?;
        validate_name(name)?;
        let supplied_key = fields.next().ok_or(Error::BadFrame)?;
        let optional=fields.next();
        let (ticket,launcher)=match optional {
            Some(value) if value.starts_with("l1.")=>(None,Some(value)),
            ticket=>(ticket,fields.next()),
        };
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let supplied_key = if supplied_key == "-" {
            ""
        } else {
            supplied_key
        };
        let expected = match role {
            Role::Host => &self.host_key,
            Role::Guest => &self.guest_key,
        };
        if !self.account_only.load(Ordering::Acquire)&&!key_matches(expected, supplied_key) {
            return Err(Error::Key);
        }
        let signed = self.signed_in(ticket)?;
        let profile = signed.as_ref().map(|(id, _)| *id);
        self.authorize_profile(role,profile)?;
        if self.require_launcher.load(Ordering::Acquire) && !launcher.is_some_and(|lease|self.launchers.valid(lease,role,profile)){return Err(Error::Launcher);}
        let name = match &signed {
            Some((_, profile_name)) if validate_name(profile_name).is_ok() => profile_name.as_str(),
            _ => name,
        };
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        if profile.is_some() && lobby.seats.values().any(|seat| seat.profile == profile) {
            return Err(Error::Ticket);
        }
        let has_host = lobby.players.values().any(|entry| entry.role == Role::Host);
        if has_host && role == Role::Host {
            return Err(Error::HostPresent);
        }
        let reserved = usize::from(self.mode == Mode::Story && !has_host && role == Role::Guest);
        if lobby.players.len() >= self.capacity.saturating_sub(reserved) {
            return Err(Error::Full);
        }
        let id = PlayerId::new(lobby.next_id);
        if let Some(lease)=launcher{self.launchers.bind(lease,id)?;}
        lobby.next_id = lobby.next_id.checked_add(1).ok_or(Error::Full)?;
        let previous = lobby.players.insert(
            id,
            Player {
                id,
                role,
                name: name.into(),
                motion: None,
            },
        );
        debug_assert!(previous.is_none());
        let token = token::issue();
        let connection = lobby.connect();
        lobby.seats.insert(
            id,
            Seat {
                datagram:None,
                character_ready:self.mode==Mode::Story,
                launcher:launcher.map(str::to_owned),
                token: token.clone(),
                connection,
                left: None,
                loaded: None,
                motion: MotionCheck::default(),
                nearby: Vec::new(),
                nearby_at: None,
                standing: Standing::default(),
                profile,
            },
        );
        if role == Role::Host && self.mode == Mode::Story {
            lobby.cast = CastTracker::default();
            lobby.reset_world();
        }
        lobby.revision = lobby.revision.saturating_add(1);
        self.audit.record("player_joined",id.get(),name);
        Ok((
            Member {
                server: self,
                id,
                role,
                connection,
            },
            token,
        ))
    }

    /// `RESUME 5 <token>`: give a member its seat back on a new
    /// connection, within `GRACE` of losing the old one (or while the old
    /// one is still open but no longer answering). The world, the story and
    /// the player id are kept; the token is replaced.
    fn resume(&self, frame: &str) -> Result<(Member<'_>, String), Error> {
        let mut fields = frame.split_whitespace();
        if fields.next() != Some("RESUME") {
            return Err(Error::BadFrame);
        }
        if fields.next() != Some(VERSION) {
            return Err(Error::Version);
        }
        let supplied = fields.next().ok_or(Error::BadFrame)?;
        token::validate(supplied)?;
        if fields.next().is_some() {
            return Err(Error::BadFrame);
        }
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        self.expire_lobby(&mut lobby);
        // Every seat is compared, so the time taken does not say which matched.
        let id = lobby
            .seats
            .iter()
            .fold(None, |found, (id, seat)| {
                let matches = key_matches(&seat.token, supplied);
                if matches { Some(*id) } else { found }
            })
            .ok_or(Error::Key)?;
        let role = lobby.players.get(&id).ok_or(Error::Key)?.role;
        if self.require_launcher.load(Ordering::Acquire) && !lobby.seats.get(&id).is_some_and(|seat|seat.launcher.as_deref().is_some_and(|lease|self.launchers.valid(lease,role,seat.profile))){return Err(Error::Launcher);}
        let connection = lobby.connect();
        let token = token::issue();
        let seat = lobby.seats.get_mut(&id).ok_or(Error::Key)?;
        seat.token = token.clone();
        seat.connection = connection;
        seat.left = None;
        if self.mode==Mode::FreeRoam{seat.character_ready=false;seat.loaded=None;seat.motion.restart();if let Some(player)=lobby.players.get_mut(&id){player.motion=None;}}
        lobby.revision = lobby.revision.saturating_add(1);
        self.audit.record("player_resumed",id.get(),"authenticated connection resumed");
        Ok((
            Member {
                server: self,
                id,
                role,
                connection,
            },
            token,
        ))
    }

    fn holds_seat(&self, member: &Member<'_>) -> bool {
        let lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        lobby
            .seats
            .get(&member.id)
            .is_some_and(|seat| seat.connection == member.connection)
    }

    fn request(&self, member: &Member<'_>, frame: &str) -> Result<String, Error> {
        self.request_for(&Requester{id:member.id,role:member.role,connection:member.connection},frame,false)
    }
    fn request_for(&self,member:&Requester,frame:&str,unreliable:bool)->Result<String,Error>{
        if !self.lobby.lock().map_err(|_|Error::Key)?.seats.get(&member.id).is_some_and(|seat|seat.connection==member.connection&&seat.left.is_none()){return Err(Error::Key);}
        if self.require_launcher.load(Ordering::Acquire) {
            let lobby=self.lobby.lock().map_err(|_|Error::Launcher)?;
            let valid=lobby.seats.get(&member.id).is_some_and(|seat|seat.launcher.as_deref().is_some_and(|lease|self.launchers.valid(lease,member.role,seat.profile)));
            if !valid{return Err(Error::Launcher);}
        }
        if matches!(frame.split_whitespace().next(), Some("RESOURCES" | "FILES" | "FETCH" | "EVENT")) {
            return match self.resources.get() {
                Some(service) => service.frame(member.id,member.connection,frame),
                None if frame == "RESOURCES" => Ok("RESOURCES 0".into()),
                None => Err(Error::Resource),
            };
        }
        self.expire_lobby(&mut self.lobby.lock().unwrap_or_else(|e|e.into_inner()));
        let mut fields = frame.split_whitespace();
        match fields.next() {
            Some("DATAGRAM") if fields.next().is_none()=>self.datagram_port.get().map(|port|format!("DATAGRAM 1 {port}")).ok_or(Error::Resource),
            Some("WORLD")=>{
                if self.mode!=Mode::FreeRoam{return Err(Error::WrongMode);}
                let payload=fields.next().ok_or(Error::BadFrame)?;if fields.next().is_some(){return Err(Error::BadFrame);}
                let players={let lobby=self.lobby.lock().map_err(|_|Error::BadFrame)?;self.world_players(&lobby)};
                let result=self.world.get().ok_or(Error::Resource)?.exchange(member.id.get(),payload,&players);
                if result.is_err()&&players.iter().any(|(id,_)|*id==member.id.get()){self.audit.refusal("world_refused",member.id.get(),"invalid shared-world state or simulation report");}
                result
            },
            Some("POLL") if fields.next().is_none() => {
                if unreliable {let lobby=self.lobby.lock().map_err(|_|Error::BadFrame)?;self.encode_state(&lobby,Some(member.id),&[])}else{self.state(Some(member.id))}
            },
            Some("SYNC") => {
                let epoch: u64 = parse_field(fields.next())?;
                let motion = Motion::parse(&mut fields)?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                // A ride or combat state the server does not believe is
                // dropped; the pose itself is checked below.
                let motion = Motion { transform: motion.transform.map(validate::sanitize), ..motion };
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let host_present = lobby
                    .players
                    .values()
                    .any(|player| player.role == Role::Host);
                let world = lobby.world_epoch;
                let now = Instant::now();
                let newer = lobby
                    .players
                    .get(&member.id)
                    .ok_or(Error::BadFrame)?
                    .motion
                    .is_none_or(|old| motion.is_newer_than(old));
                let open = newer && epoch == world && (self.mode == Mode::FreeRoam || host_present);
                // Only after this member reported the world loaded, and only
                // motion that passes the server's checks.
                let accepted = open
                    && lobby.seats.get_mut(&member.id).is_some_and(|seat| {
                        if seat.connection!=member.connection||seat.loaded!=Some(world)||(self.requires_character()&&!seat.character_ready){return false;}
                        let before=seat.motion.refused;
                        let accepted=match self.mode{Mode::FreeRoam=>seat.motion.accept_roleplay(motion.transform,now),Mode::Story=>seat.motion.accept(motion.transform,now)};
                        if seat.motion.refused>before{self.audit.refusal("motion_refused",member.id.get(),"movement exceeded server plausibility bounds; heuristic only");}
                        accepted
                    });
                if accepted {
                    let player = lobby.players.get_mut(&member.id).ok_or(Error::BadFrame)?;
                    player.motion = Some(motion);
                    lobby.revision = lobby.revision.saturating_add(1);
                    if let Some(pose) = motion.transform {
                        lobby.observe(member.id, pose, now);
                    }
                    // The motion is stored first so that a cast change
                    // below clears it with the rest of the old world.
                    if member.role == Role::Host && lobby.story.is_some()
                        && !lobby.forced_cast
                        && let Some(cast) = lobby.cast.motion(motion.transform, now)
                    {
                        lobby.assign_cast(cast);
                    }
                }
                let wounds = if unreliable{Vec::new()}else{lobby.take_wounds(member.id)};
                self.encode_state(&lobby, Some(member.id), &wounds)
            }
            Some("HITS") => {
                let epoch: u64 = parse_field(fields.next())?;
                let count: usize = parse_field(fields.next())?;
                if count > MAX_HITS {
                    return Err(Error::BadFrame);
                }
                let hits = (0..count)
                    .map(|_| Hit::parse(fields.next().ok_or(Error::BadFrame)?))
                    .collect::<Result<Vec<_>, _>>()?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let world = lobby.world_epoch;
                if epoch == world && lobby.seats.get(&member.id).is_some_and(|seat| seat.loaded == Some(world)&&(!self.requires_character()||seat.character_ready)) {
                    let now = Instant::now();
                    for hit in hits {
                        let target=match hit{Hit::Player(id,_)|Hit::Local(id,_)=>Some(id),Hit::Hostile{..}=>None};
                        if self.requires_character()&&target.is_some_and(|id|!lobby.seats.get(&id).is_some_and(|seat|seat.character_ready)){continue;}
                        lobby.hit(member.id,hit,now,self.mode);
                    }
                    lobby.revision = lobby.revision.saturating_add(1);
                }
                Ok("OK".into())
            }
            Some("NEARBY") => {
                let epoch: u64 = parse_field(fields.next())?;
                let count: usize = parse_field(fields.next())?;
                if count > MAX_HOSTILES {
                    return Err(Error::BadFrame);
                }
                let reported = (0..count)
                    .map(|_| Hostile::parse(fields.next().ok_or(Error::BadFrame)?))
                    .collect::<Result<Vec<_>, _>>()?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let world = lobby.world_epoch;
                let reporter = lobby
                    .players
                    .get(&member.id)
                    .and_then(|player| player.motion)
                    .and_then(|motion| motion.transform);
                let seat = lobby.seats.get_mut(&member.id).ok_or(Error::BadFrame)?;
                // Only from a member in the current world with an accepted
                // pose, and only those the server believes (`validate`).
                if epoch == world && seat.loaded == Some(world) {
                    seat.nearby = reporter.map_or_else(Vec::new, |pose| validate::nearby(pose, reported));
                    seat.nearby_at = Some(Instant::now());
                    lobby.revision = lobby.revision.saturating_add(1);
                }
                Ok("OK".into())
            }
            Some("LOADED") => {
                let epoch: u64 = parse_field(fields.next())?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                // A report for an older world arrives after a reset and
                // changes nothing; the client reports the new one next.
                if epoch == lobby.world_epoch
                    && let Some(seat) = lobby.seats.get_mut(&member.id)
                {
                    seat.loaded = Some(epoch);
                }
                Ok("OK".into())
            }
            Some("OBSERVE") => {
                let control = Control::parse(&mut fields)?;
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                if lobby.story.is_none() {
                    return Err(Error::WrongMode);
                }
                if member.role != Role::Host {
                    return Err(Error::HostOnly);
                }
                lobby.cast.observe(control, Instant::now());
                Ok("OK".into())
            }
            Some("PROGRESS") => {
                let next = StoryCheckpoint {
                    mission: parse_field(fields.next())?,
                    checkpoint: parse_field(fields.next())?,
                };
                if fields.next().is_some() {
                    return Err(Error::BadFrame);
                }
                let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
                let previous = lobby.story.ok_or(Error::WrongMode)?;
                if member.role != Role::Host {
                    return Err(Error::HostOnly);
                }
                match self.missions.judge(previous.checkpoint, next) {
                    Verdict::Unchanged => {}
                    Verdict::Advance => {
                        lobby.story = Some(StoryState {
                            checkpoint: Some(next),
                            ..previous
                        });
                        lobby.revision = lobby.revision.saturating_add(1);
                    }
                    Verdict::NewWorld { cast } => {
                        lobby.story = Some(StoryState {
                            cast: cast.unwrap_or(previous.cast),
                            checkpoint: Some(next),
                            ..previous
                        });
                        lobby.forced_cast = cast.is_some();
                        lobby.reset_world();
                        lobby.revision = lobby.revision.saturating_add(1);
                    }
                    Verdict::Refused => return Err(Error::Progress),
                }
                Ok("OK".into())
            }
            _ => Err(Error::BadFrame),
        }
    }

    /// The lobby as `viewer` is sent it, or all of it for inspection.
    fn state(&self, viewer: Option<PlayerId>) -> Result<String, Error> {
        let mut lobby = self.lobby.lock().unwrap_or_else(|e| e.into_inner());
        let wounds = viewer.map_or_else(Vec::new, |id| lobby.take_wounds(id));
        self.encode_state(&lobby, viewer, &wounds)
    }

    /// Inspection sees every player's motion. A member sees other players'
    /// motion only once it has loaded the current world, and only for
    /// players near its own pose (`validate`); the others are listed without
    /// motion.
    /// After the players, a member is sent whose game runs its police (when
    /// not its own) and `wounds`, the damage ordered on its hostiles.
    fn encode_state(&self, lobby: &Lobby, viewer: Option<PlayerId>, wounds: &[Wound]) -> Result<String, Error> {
        use std::fmt::Write as _;
        let filter = viewer
            .map(|id| {
                let loaded = lobby.seats.get(&id).and_then(|seat| seat.loaded) == Some(lobby.world_epoch);
                let pose = lobby
                    .players
                    .get(&id)
                    .and_then(|player| player.motion)
                    .and_then(|motion| motion.transform)
                    .filter(|_| loaded);
                (id, pose)
            });
        let mut frame = format!(
            "STATE {} {} {} {}",
            self.mode.name(),
            lobby.revision,
            lobby.world_epoch,
            self.capacity
        );
        if let Some(story) = lobby.story {
            write_story(story, &mut frame)?;
        }
        for player in lobby.players.values() {
            write!(
                frame,
                " {}:{}:{}",
                player.id,
                player.role.name(),
                player.name
            )
            .map_err(|_| Error::BadFrame)?;
            let visible = match filter {
                None => true,
                Some((id, _)) if id == player.id => true,
                Some((_, pose)) => pose.is_some_and(|viewer| {
                    player
                        .motion
                        .and_then(|motion| motion.transform)
                        .is_some_and(|other| validate::within_interest(viewer, other))
                }),
            };
            if let Some(motion) = player.motion.filter(|_| visible) {
                // Health and wanted level as the server keeps them.
                let standing = lobby.seats.get(&player.id).map(|seat| &seat.standing);
                let transform = motion.transform.map(|pose| standing.map_or(pose, |standing| standing.apply(pose)));
                Motion { transform, ..motion }.write(':', &mut frame)?;
            }
        }
        if let Some(owner) = viewer.and_then(|id| lobby.police_owner(id)) {
            write_police_by(owner, &mut frame)?;
        }
        for wound in wounds {
            wound.write(&mut frame)?;
        }
        for seen in self.hostiles_for(lobby, filter, Instant::now()) {
            seen.write(&mut frame)?;
        }
        if let Some(world)=self.world.get(){world.append(&mut frame)?;}
        Ok(frame)
    }

    /// The other players' hostiles a member is sent: those still fresh
    /// (`validate::NEARBY_FRESH`), within its interest, nearest first, at
    /// most `MAX_HOSTILES_SHOWN`. Inspection (`None`) sees the first of all.
    /// A member that has not loaded the world or has no pose sees none.
    fn hostiles_for(
        &self,
        lobby: &Lobby,
        filter: Option<(PlayerId, Option<romevi_session::Transform>)>,
        now: Instant,
    ) -> Vec<Seen> {
        let mut seen: Vec<(f32, Seen)> = Vec::new();
        for (owner, seat) in &lobby.seats {
            let fresh = seat
                .nearby_at
                .is_some_and(|at| now.saturating_duration_since(at) <= validate::NEARBY_FRESH);
            if !fresh || seat.left.is_some() {
                continue;
            }
            for hostile in &seat.nearby {
                let distance = match filter {
                    None => 0.0,
                    Some((viewer, _)) if viewer == *owner => continue,
                    Some((_, None)) => continue,
                    Some((_, Some(pose))) => {
                        let distance = validate::distance(pose, hostile.transform);
                        if distance > validate::INTEREST_RADIUS {
                            continue;
                        }
                        distance
                    }
                };
                seen.push((distance, Seen { owner: *owner, hostile: *hostile }));
            }
        }
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        seen.into_iter().take(MAX_HOSTILES_SHOWN).map(|(_, seen)| seen).collect()
    }
}

impl Lobby {
    fn take_wounds(&mut self, id: PlayerId) -> Vec<Wound> {
        self.seats.get_mut(&id).map_or_else(Vec::new, |seat| std::mem::take(&mut seat.standing.wounds))
    }

    fn connect(&mut self) -> u64 {
        let connection = self.next_connection;
        self.next_connection = self.next_connection.wrapping_add(1).max(1);
        connection
    }

    fn reset_world(&mut self) {
        self.world_epoch = self.world_epoch.saturating_add(1);
        for player in self.players.values_mut() {
            player.motion = None;
        }
        for seat in self.seats.values_mut() {
            seat.motion.restart();
            seat.nearby.clear();
            seat.nearby_at = None;
            seat.standing = Standing::default();
        }
    }

    fn pose(&self, id: PlayerId) -> Option<romevi_session::Transform> {
        self.players.get(&id).and_then(|player| player.motion).and_then(|motion| motion.transform)
    }

    /// Every member with a pose, its wanted level as the server keeps it.
    fn wanted(&self) -> Vec<Wanted> {
        self.seats
            .iter()
            .filter(|(_, seat)| seat.left.is_none())
            .map(|(id, seat)| Wanted { id: *id, pose: self.pose(*id), wanted: seat.standing.wanted })
            .collect()
    }

    /// Whose game runs the police around `id`, when not its own.
    fn police_owner(&self, id: PlayerId) -> Option<PlayerId> {
        let members = self.wanted();
        let viewer = members.iter().find(|member| member.id == id)?;
        fights::police_owner(*viewer, &members)
    }

    /// Take a member's accepted pose into its standing: its health, its
    /// wanted level and the crimes it did with others near it.
    fn observe(&mut self, id: PlayerId, pose: romevi_session::Transform, now: Instant) {
        let owner = self.police_owner(id);
        let members = self.wanted();
        // Those whose police this member's game runs, before its level changes.
        let following: Vec<PlayerId> = members
            .iter()
            .filter(|member| member.id != id && fights::police_owner(**member, &members) == Some(id))
            .map(|member| member.id)
            .collect();
        let Some(seat) = self.seats.get_mut(&id) else {
            return;
        };
        let rose = seat.standing.observe(pose, owner.is_some(), now);
        let wanted = seat.standing.wanted;
        if wanted == 0 {
            // The police lost this player: they lost those with it too.
            for other in &following {
                if let Some(seat) = self.seats.get_mut(other) {
                    seat.standing.clear_wanted();
                }
            }
        }
        if rose {
            // Crimes done together: those near who fought recently.
            for member in &members {
                let near = member.pose.is_some_and(|other| validate::distance(pose, other) <= fights::TOGETHER);
                if member.id != id
                    && near
                    && let Some(seat) = self.seats.get_mut(&member.id)
                    && seat.standing.fought_recently(now)
                {
                    seat.standing.raise(wanted, now);
                }
            }
        }
    }

    /// Judge one hit `shooter`'s game saw (`fights`).
    fn hit(&mut self,shooter:PlayerId,hit:Hit,now:Instant,mode:Mode){
        let Some(from) = self.pose(shooter) else {
            return;
        };
        if mode==Mode::FreeRoam&&self.seats.get(&shooter).is_some_and(|seat|seat.standing.apply(from).combat().is_some_and(|combat|combat.health==0)){return;}
        let reaches = |pose: Option<romevi_session::Transform>| {
            pose.is_some_and(|pose| validate::distance(from, pose) <= fights::HIT_REACH)
        };
        if !self.seats.get_mut(&shooter).is_some_and(|seat| seat.standing.may_hit(now)) {
            return;
        }
        match hit {
            Hit::Player(target, amount) if target != shooter && reaches(self.pose(target))&&self.seats.get(&target).is_some_and(|seat|seat.left.is_none()&&seat.connection!=0&&seat.loaded==Some(self.world_epoch)) => {
                if let Some(seat) = self.seats.get_mut(&target) {
                    let damage=match mode{Mode::Story=>fights::friendly(amount),Mode::FreeRoam=>amount.min(romevi_session::MAX_HIT)};
                    seat.standing.hurt(damage);
                }
            }
            Hit::Hostile { owner, id, amount } if owner != shooter => {
                let fresh = |seat: &Seat| {
                    seat.left.is_none()
                        && seat.nearby_at.is_some_and(|at| now.saturating_duration_since(at) <= validate::NEARBY_FRESH)
                };
                let known = self.seats.get(&owner).filter(|seat| fresh(seat)).is_some_and(|seat| {
                    seat.nearby.iter().any(|hostile| hostile.id == id && reaches(Some(hostile.transform)))
                });
                if !known {
                    return;
                }
                if let Some(seat) = self.seats.get_mut(&owner) {
                    seat.standing.wound(Wound { id, amount: amount.min(fights::HOSTILE_MOST) });
                }
                if let Some(seat) = self.seats.get_mut(&shooter) {
                    seat.standing.fought(now);
                    seat.standing.raise(1, now);
                }
            }
            // Only the game that runs the police around the target may say
            // its world hurt the target.
            Hit::Local(target, amount)
                if target != shooter && reaches(self.pose(target)) && self.police_owner(target) == Some(shooter) =>
            {
                if let Some(seat) = self.seats.get_mut(&target) {
                    seat.standing.hurt(amount.min(fights::LOCAL_MOST));
                }
            }
            _ => {}
        }
    }

    /// Free a seat. A Story host leaving ends the story, as it always has.
    fn remove(&mut self, id: PlayerId, mode: Mode) {
        self.seats.remove(&id);
        let Some(player) = self.players.remove(&id) else {
            return;
        };
        if player.role == Role::Host && mode == Mode::Story {
            self.story = Some(StoryState::default());
            self.cast = CastTracker::default();
            self.forced_cast = false;
            self.reset_world();
        }
        self.revision = self.revision.saturating_add(1);
    }

    /// Free the seats whose connection dropped more than `GRACE` ago.
    fn expire(&mut self, now: Instant, mode: Mode) {
        let expired: Vec<PlayerId> = self
            .seats
            .iter()
            .filter(|(_, seat)| seat.left.is_some_and(|left| now.saturating_duration_since(left) >= GRACE))
            .map(|(id, _)| *id)
            .collect();
        for id in expired {
            self.remove(id, mode);
        }
    }

    /// Publish a cast the server decided, resetting the world when it
    /// changes (`changes_world`).
    fn assign_cast(&mut self, cast: StoryCast) {
        let Some(previous) = self.story else { return };
        let next = StoryState { cast, ..previous };
        if next == previous {
            return;
        }
        self.story = Some(next);
        if changes_world(previous, next) {
            self.reset_world();
        }
        self.revision = self.revision.saturating_add(1);
    }
}

/// Whether moving from one Story state to the next replaces the world both
/// players are in: a new cast or a new mission does, a later checkpoint in
/// the same mission does not. Motion from the old world is then dropped.
fn changes_world(previous: StoryState, next: StoryState) -> bool {
    previous.cast != next.cast
        || previous.checkpoint.map(|mark| mark.mission) != next.checkpoint.map(|mark| mark.mission)
}

/// The character each role plays in a cast, host first. Only the server
/// decides this; clients show what `STATE` carries.
const fn cast_characters(cast: StoryCast) -> [Option<StoryCharacter>; 2] {
    use StoryCharacter::{Jason, Lucia};
    match cast {
        StoryCast::Prologue => [Some(Jason), Some(Jason)],
        StoryCast::LuciaSolo => [Some(Lucia), None],
        StoryCast::Duo => [Some(Jason), Some(Lucia)],
        StoryCast::DuoLuciaHost => [Some(Lucia), Some(Jason)],
    }
}

/// Write the Story part of `STATE`: the cast, the checkpoint and each role's
/// character, which the client reads with `StoryState::parse`.
fn write_story(story: StoryState, frame: &mut String) -> Result<(), Error> {
    use std::fmt::Write as _;
    let cast = match story.cast {
        StoryCast::Prologue => "prologue",
        StoryCast::LuciaSolo => "lucia-solo",
        StoryCast::Duo => "duo",
        StoryCast::DuoLuciaHost => "duo-lucia-host",
    };
    write!(frame, " {cast}").map_err(|_| Error::BadFrame)?;
    match story.checkpoint {
        Some(mark) => write!(frame, " {} {}", mark.mission, mark.checkpoint),
        None => write!(frame, " -"),
    }
    .map_err(|_| Error::BadFrame)?;
    let [host, guest] = cast_characters(story.cast);
    write!(frame, " {} {}", StoryCharacter::wire(host), StoryCharacter::wire(guest)).map_err(|_| Error::BadFrame)
}

/// Check a one-shot `INSPECT <version> <guest key>` request. Inspection
/// reads the roster with the guest credential and never occupies a seat.
fn authenticate(frame: &str, expected_key: &str) -> Result<(), Error> {
    let mut fields = frame.split_whitespace();
    if fields.next() != Some("INSPECT") {
        return Err(Error::BadFrame);
    }
    if fields.next() != Some(VERSION) {
        return Err(Error::Version);
    }
    let supplied_key = fields.next().ok_or(Error::BadFrame)?;
    if fields.next().is_some() {
        return Err(Error::BadFrame);
    }
    let supplied_key = if supplied_key == "-" { "" } else { supplied_key };
    if !key_matches(expected_key, supplied_key) {
        return Err(Error::Key);
    }
    Ok(())
}

fn key_matches(expected: &str, supplied: &str) -> bool {
    expected.len() == supplied.len()
        && expected
            .bytes()
            .zip(supplied.bytes())
            .fold(0, |diff, (a, b)| diff | (a ^ b))
            == 0
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
impl Shared {
    /// Free a seat at once, as if its grace time had passed.
    fn remove_now(&self, id: PlayerId) {
        self.lobby
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id, self.mode);
    }
}

#[cfg(test)]
impl Lobby {
    /// Move every dropped connection's departure into the past instead of
    /// sleeping through the grace time.
    fn rewind_departures(&mut self, by: Duration) {
        for seat in self.seats.values_mut() {
            if let Some(left) = seat.left.as_mut()
                && let Some(earlier) = left.checked_sub(by)
            {
                *left = earlier;
            }
        }
    }
}

#[cfg(test)]
mod story_tests;
