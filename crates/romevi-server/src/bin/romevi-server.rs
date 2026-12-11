use std::{env, net::SocketAddr, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use clap::Parser;
use romevi_session::{DEFAULT_ADDRESS, Mode, Role, StoryCast, StoryCharacter};
use romevi_server::{MissionTable, Server, ServerOptions, portal};

#[derive(Debug, Parser)]
#[command(name = "romevi-server", about = "Dedicated server for ROME VI multiplayer sessions")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    /// Run the public metadata directory. No game keys or profiles are stored.
    Directory{#[arg(long,default_value="0.0.0.0:46059")]listen:SocketAddr,#[arg(long,hide=true)]allow_local:bool},
    /// Generate server.cfg and permissions.cfg without overwriting existing files.
    Init {#[arg(long,default_value=".")] directory:PathBuf},
    /// Start a dedicated server. With no arguments, starts a local Story lobby.
    Serve(ServeOptions),
    /// Print the server's sign-in public key, for the launcher's settings.
    AuthKey {
        #[arg(long)]
        accounts: PathBuf,
    },
    /// List the player profiles.
    Profiles {
        #[arg(long)]
        accounts: PathBuf,
    },
    /// List connected players without occupying a lobby seat.
    Inspect {
        #[arg(long, default_value = DEFAULT_ADDRESS)]
        server: SocketAddr,
        /// Retained for compatibility; read-only inspection has no player name.
        #[arg(long, default_value = "romevi-inspect")]
        name: String,
    },
}

#[derive(Debug, Default, clap::Args)]
struct ServeOptions {
    #[arg(long)]launcher_files:Option<PathBuf>,
    #[arg(long)]game_files:Option<PathBuf>,
    #[arg(long)]master_directory:bool,
    /// Transitional existing installations only. New online hosts use accounts.
    #[arg(long,hide=true)]legacy_access_keys:bool,
    /// Account ids allowed to occupy the Story host seat (repeat for each host).
    #[arg(long)]story_host_profile:Vec<u64>,
    /// Directory to advertise this server to; omitted servers remain private.
    #[arg(long)]directory:Option<SocketAddr>,
    #[arg(long)]public_game_port:Option<u16>,
    #[arg(long)]name:Option<String>,
    #[arg(long)]
    udp_listen:Option<SocketAddr>,
    /// FiveM-style settings and ordered ensure/start resource directives.
    #[arg(long)]
    config:Option<PathBuf>,
    /// Operator-owned, measured population seeds; never imported from a save.
    #[arg(long)]
    world_population:Option<PathBuf>,
    #[arg(long)]
    world_database:Option<PathBuf>,
    #[arg(long)]
    world_weather:Option<u32>,
    #[arg(long)]
    require_launcher:bool,

        #[arg(long)]
        listen: Option<SocketAddr>,
        #[arg(long)]
        mode: Option<Mode>,
        /// Defaults to 2 in story and 4 in free-roam.
        #[arg(long)]
        capacity: Option<usize>,
        /// Mission table for the Story host: which mission may follow
        /// which, and the cast a mission needs. Kept with the server, never
        /// sent to clients. Without it every mission change is accepted.
        #[arg(long)]
        missions: Option<PathBuf>,
        /// Player profiles database: turns on launcher sign-in (`AUTH`).
        #[arg(long)]
        accounts: Option<PathBuf>,
        /// More blocked words for player names, one per line.
        #[arg(long, requires = "accounts")]
        blocked_names: Option<PathBuf>,
    /// Folder of Lua resources; server.cfg `ensure` lines choose which start.
    #[arg(long)]
    resources: Option<PathBuf>,
    /// SQLite database for Lua resources, separate from launcher accounts.
    #[arg(long)]
    script_database: Option<PathBuf>,
    /// Enable authenticated proximity voice (metres), off unless supplied.
    #[arg(long)]
    voice_radius: Option<f32>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Directory{listen,allow_local})=>{let directory=romevi_server::discovery::Directory::bind(listen,allow_local)?;println!("ROME VI server directory on {}",directory.local_addr()?);directory.run().context("running server directory")},
        Some(Command::Init{directory})=>{
            for path in romevi_server::config::Settings::initialize(&directory)?{println!("Created {}",path.display());}
            println!("Review server.cfg, then run: romevi-server serve --config server.cfg");Ok(())
        },
        Some(Command::Serve(options)) => serve(options),
        Some(Command::Inspect { server, name }) => inspect(server, &name),
        Some(Command::AuthKey { accounts }) => {
            println!("{}", open_accounts(&accounts, None, None)?.public_key());
            Ok(())
        }
        Some(Command::Profiles { accounts }) => {
            let accounts = open_accounts(&accounts, None, None)?;
            for p in accounts.store().profiles()? {
                println!("{}  {:<20}  {:<5}  account: {}  last seen {}", p.id, p.name, romevi_session::StoryCharacter::wire(p.character), p.account, p.last_seen);
            }
            Ok(())
        }
        None => serve(ServeOptions::default()),
    }
}

fn serve(options: ServeOptions) -> Result<()> {
    let ServeOptions { launcher_files,game_files,master_directory,legacy_access_keys,story_host_profile,directory,public_game_port,name,udp_listen,config,world_population,world_database,world_weather,require_launcher,listen, mode, capacity, missions, accounts, blocked_names, resources, script_database, voice_radius } = options;
    let mut settings=match config{Some(path)=>romevi_server::config::Settings::load(&path)?,None=>Default::default()};
    // Players sign in with their portal account; the license (if any) uses the same portal.
    let portal_url=settings.portal_url.take().unwrap_or_else(||romevi_server::auth::portal::DEFAULT_PORTAL.to_owned());
    let license=match settings.license_key.take(){
        Some(key)=>Some(Arc::new(portal::Portal::new(&portal_url,&key)?)),
        None=>None,
    };
    let listen=listen.or(settings.listen).unwrap_or(DEFAULT_ADDRESS.parse()?);
    let udp_listen=udp_listen.or(settings.udp);
    let mode=mode.or(settings.mode).unwrap_or(Mode::Story);
    let capacity=capacity.or(settings.capacity);
    let accounts=accounts.or(settings.accounts);
    let resources=resources.or(settings.resources);
    let script_database=script_database.or(settings.script_database).unwrap_or_else(||"framework.sqlite".into());
    let world_database=world_database.or(settings.world_database).unwrap_or_else(||"world.sqlite".into());
    let world_population=world_population.or(settings.world_population);
    let world_weather=world_weather.or(settings.world_weather);
    let voice_radius=voice_radius.or(settings.voice_radius);
    let require_launcher=require_launcher||settings.require_launcher;
    let directory=directory.or(settings.directory);let public_game_port=public_game_port.or(settings.public_port).unwrap_or(listen.port());let name=name.or(settings.hostname);
    anyhow::ensure!(directory.is_none()||accounts.is_some(),"public advertisement requires account-backed launcher access");
    anyhow::ensure!(world_population.is_none()||mode==Mode::FreeRoam,"population is available only in Roleplay");
    anyhow::ensure!(!require_launcher || accounts.is_some(),"launcher enforcement requires --accounts for the pinned server identity");
    let missions = match missions {
        Some(path) => {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading the mission table {}", path.display()))?;
            MissionTable::parse(&text).map_err(anyhow::Error::msg)?
        }
        None => MissionTable::default(),
    };
    let table_size = missions.len();
    let mut capacity = capacity.unwrap_or(match mode {
        Mode::Story => 2,
        Mode::FreeRoam => 4,
    });
    // The license lease comes first: a key runs one server at a time.
    let report=portal::Report{hostname:name.clone().unwrap_or_else(||"ROME VI dedicated server".into()),game_mode:mode.name().into(),version:romevi_session::VERSION.into(),port:public_game_port,max_players:capacity};
    let lease=match &license{
        Some(portal)=>{
            let lease=portal::open_lease(portal,&report).context("opening the license lease")?;
            if lease.max_players<capacity{
                anyhow::ensure!(lease.max_players>=2,"the license's plan allows {} players; a server needs 2",lease.max_players);
                println!("Player slots capped at {} by the license's plan",lease.max_players);
                capacity=lease.max_players;
            }
            Some(lease)
        }
        None=>{eprintln!("No license_key in server.cfg: this server is private (not in the server list, no portal assets).");None}
    };
    let report=portal::Report{max_players:capacity,..report};
    let assets=match &license{Some(portal)=>portal::load_assets(portal).context("loading portal assets")?,None=>Default::default()};
    let host_key = env::var("ROMEVI_COOP_HOST_KEY").unwrap_or_default();
    let guest_key = env::var("ROMEVI_COOP_GUEST_KEY").unwrap_or_default();
    let server_options = ServerOptions {
        listen,
        mode,
        capacity,
        host_key,
        guest_key,
        missions,
    };
    let hosts=if story_host_profile.is_empty(){settings.story_hosts}else{story_host_profile};
    let server = if accounts.is_some()&&!legacy_access_keys{Server::bind_accounts(server_options,&hosts)}else{Server::bind(server_options)}
    .with_context(|| format!("starting the dedicated server at {listen}"))?;
    server.set_name(name.as_deref().unwrap_or("ROME VI dedicated server"))?;
    if master_directory||settings.master_directory{server.enable_directory()?;}
    match (launcher_files.or(settings.launcher_files),game_files.or(settings.game_files)){(Some(launcher),Some(game))=>server.set_downloads(&launcher,&game)?,(None,None)=>{},_=>anyhow::bail!("launcher_files and game_files must be configured together"),}
    if require_launcher{server.require_launcher();}
    if mode==Mode::FreeRoam{server.set_world(&world_database,world_weather)?;}
    if let Some(path)=world_population{server.set_population(&path)?;}
    if let Some(root) = resources {
        if settings.starts.is_empty(){eprintln!("server.cfg starts no resources; add `ensure <name>` lines to run some");}
        server.set_resources_with_assets(root, script_database,settings.starts,assets)?;
        server.resource_console()?;
    }
    if let Some(radius) = voice_radius { server.set_voice(radius)?; }
    let udp=udp_listen.map(|address|server.set_datagrams(address)).transpose()?;
    println!(
        "{} on {} · {} lobby · {} slots",
        name.as_deref().unwrap_or("ROME VI dedicated server"),
        server.local_addr()?,
        mode.name(),
        capacity
    );
    if let Some(address)=udp{println!("Authenticated UDP state on {address}; reliable control remains on TCP");}
    if table_size > 0 {
        println!("Mission table · {table_size} missions");
    }
    if let Some(path) = accounts {
        let accounts = open_accounts(&path, blocked_names.as_deref(), Some(&portal_url))?;
        println!("Player profiles · {} · sign-in key {} · accounts from {}", path.display(), accounts.public_key(), accounts.portal());
        server.set_accounts(accounts);
    }
    if let Some(directory)=directory{server.advertise(directory,public_game_port)?;println!("Advertising to directory {directory}; online access uses accounts and live launcher sessions");}
    if let (Some(portal),Some(lease))=(license,lease){
        server.keep_lease(portal.clone(),report,lease)?;
        ctrlc::set_handler(move||{portal.release();std::process::exit(0);}).context("installing the shutdown handler")?;
        println!("Licensed · listed on the portal while running");
    }
    server.run().context("running the dedicated server")
}

fn inspect(server: SocketAddr, _name: &str) -> Result<()> {
    let key = env::var("ROMEVI_COOP_GUEST_KEY").unwrap_or_default();
    let snapshot = romevi_session::inspect(server, &key)
        .context("requesting the lobby roster")?;
    println!(
        "{} lobby · {}/{} connected",
        snapshot.mode.name(),
        snapshot.players.len(),
        snapshot.capacity
    );
    for player in &snapshot.players {
        let role = match player.role {
            Role::Host => "host",
            Role::Guest => "guest",
        };
        let character = match snapshot.story.and_then(|story| story.character(player.role)) {
            Some(StoryCharacter::Jason) => " · Jason",
            Some(StoryCharacter::Lucia) => " · Lucia",
            None => "",
        };
        if let Some(pose) = player.motion.and_then(|motion| motion.transform) {
            let [x, y, z] = pose.position();
            println!(
                "{}  {}  {role}{character}  ({x:.2}, {y:.2}, {z:.2})",
                player.id, player.name
            );
        } else {
            println!("{}  {}  {role}{character}", player.id, player.name);
        }
    }
    if let Some(story) = snapshot.story {
        println!("{}", match story.cast {
            StoryCast::Prologue => "Prologue · both players assigned Jason",
            StoryCast::LuciaSolo => "Story Co-op · host Lucia, guest awaiting assignment",
            StoryCast::Duo => "Story Co-op · host Jason and guest Lucia",
            StoryCast::DuoLuciaHost => "Story Co-op · host Lucia and guest Jason",
        });
        if let Some(mark) = story.checkpoint {
            println!("Story mission {}, checkpoint {}", mark.mission, mark.checkpoint);
        }
    }
    Ok(())
}

/// The profile store with sign-in; `portal` fetches the portal's keys (None for commands that
/// only read the store).
fn open_accounts(path: &std::path::Path, blocked: Option<&std::path::Path>, portal: Option<&str>) -> Result<romevi_server::auth::Auth> {
    let mut rules = romevi_server::names::Rules::default();
    if let Some(file) = blocked {
        let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        rules = rules.with_words(&text);
    }
    let store = romevi_server::accounts::Store::open(path, rules)?;
    let keys = match portal {
        Some(url) => romevi_server::auth::PortalKeys::online(url, &store),
        None => romevi_server::auth::PortalKeys::fixed(romevi_server::auth::portal::DEFAULT_PORTAL, Vec::new()),
    };
    romevi_server::auth::Auth::new(store, keys)
}
