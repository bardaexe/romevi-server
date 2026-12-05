use std::{env, net::SocketAddr, path::PathBuf};

use anyhow::{Context, Result};
use clap::Parser;
use darner_session::{DEFAULT_ADDRESS, Mode, Role, StoryCast, StoryCharacter};
use darner_session_server::{MissionTable, Server, ServerOptions};

#[derive(Debug, Parser)]
#[command(about = "Dedicated server for private Darner multiplayer sessions")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    /// Start a dedicated server. With no arguments, starts a local Story lobby.
    Serve {
        #[arg(long, default_value = DEFAULT_ADDRESS)]
        listen: SocketAddr,
        #[arg(long, default_value = "story")]
        mode: Mode,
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
    },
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
        #[arg(long, default_value = "darner-inspect")]
        name: String,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Some(Command::Serve {
            listen,
            mode,
            capacity,
            missions,
            accounts,
            blocked_names,
        }) => serve(listen, mode, capacity, missions, accounts, blocked_names),
        Some(Command::Inspect { server, name }) => inspect(server, &name),
        Some(Command::AuthKey { accounts }) => {
            println!("{}", open_accounts(&accounts, None)?.public_key());
            Ok(())
        }
        Some(Command::Profiles { accounts }) => {
            let accounts = open_accounts(&accounts, None)?;
            for p in accounts.store().profiles()? {
                println!("{}  {:<20}  {:<5}  discord: {}  last seen {}", p.id, p.name, darner_session::StoryCharacter::wire(p.character), p.discord_name, p.last_seen);
            }
            Ok(())
        }
        None => serve(DEFAULT_ADDRESS.parse()?, Mode::Story, None, None, None, None),
    }
}

fn serve(
    listen: SocketAddr,
    mode: Mode,
    capacity: Option<usize>,
    missions: Option<PathBuf>,
    accounts: Option<PathBuf>,
    blocked_names: Option<PathBuf>,
) -> Result<()> {
    let missions = match missions {
        Some(path) => {
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("reading the mission table {}", path.display()))?;
            MissionTable::parse(&text).map_err(anyhow::Error::msg)?
        }
        None => MissionTable::default(),
    };
    let table_size = missions.len();
    let capacity = capacity.unwrap_or(match mode {
        Mode::Story => 2,
        Mode::FreeRoam => 4,
    });
    let host_key = env::var("DARNER_COOP_HOST_KEY").unwrap_or_default();
    let guest_key = env::var("DARNER_COOP_GUEST_KEY").unwrap_or_default();
    let server = Server::bind(ServerOptions {
        listen,
        mode,
        capacity,
        host_key,
        guest_key,
        missions,
    })
    .with_context(|| format!("starting the dedicated server at {listen}"))?;
    println!(
        "Darner dedicated server on {} · {} lobby · {} slots",
        server.local_addr()?,
        mode.name(),
        capacity
    );
    if table_size > 0 {
        println!("Mission table · {table_size} missions");
    }
    if let Some(path) = accounts {
        let accounts = open_accounts(&path, blocked_names.as_deref())?;
        println!("Player profiles · {} · sign-in key {}", path.display(), accounts.public_key());
        server.set_accounts(accounts);
    }
    server.run().context("running the dedicated server")
}

fn inspect(server: SocketAddr, _name: &str) -> Result<()> {
    let key = env::var("DARNER_COOP_GUEST_KEY").unwrap_or_default();
    let snapshot = darner_session::inspect(server, &key)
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

fn open_accounts(path: &std::path::Path, blocked: Option<&std::path::Path>) -> Result<darner_session_server::auth::Auth> {
    let mut rules = darner_session_server::names::Rules::default();
    if let Some(file) = blocked {
        let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        rules = rules.with_words(&text);
    }
    let store = darner_session_server::accounts::Store::open(path, rules)?;
    darner_session_server::auth::Auth::new(store, darner_session_server::auth::discord_user)
}
