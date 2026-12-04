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
        }) => serve(listen, mode, capacity, missions),
        Some(Command::Inspect { server, name }) => inspect(server, &name),
        None => serve(DEFAULT_ADDRESS.parse()?, Mode::Story, None, None),
    }
}

fn serve(
    listen: SocketAddr,
    mode: Mode,
    capacity: Option<usize>,
    missions: Option<PathBuf>,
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
        let character = match snapshot.story.and_then(|story| story.cast.character(player.role)) {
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
