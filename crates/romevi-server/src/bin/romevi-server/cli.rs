// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The command line: every setting is in server.toml, so the program takes only commands.
use clap::{Args, Parser, Subcommand};
use romevi_quic::Fingerprint;
use romevi_session::DEFAULT_ADDRESS;
use std::{net::SocketAddr, path::PathBuf};

/// Where the profile store is, seen from the server's folder.
pub(crate) const ACCOUNTS: &str = "db/profiles.redb";

/// Every setting is in server.toml: the program itself takes only these commands.
#[derive(Debug, Parser)]
#[command(
    name = "romevi-server",
    version,
    about = "Dedicated server for ROME VI multiplayer sessions"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Write a starter server.toml, permissions.toml, secrets.toml and mods.toml; files already there are
    /// left alone
    Init {
        /// The server's folder
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Run the server from server.toml in this folder, or the one beside the program (also what
    /// running with no command does). secrets.toml needs the server's license key from the portal
    Serve(ServeOptions),
    /// Read the configuration as `serve` does and say what is wrong with it, or what it holds;
    /// starts nothing
    Check(ServeOptions),
    /// Print the server key, which players' games check. It lives in db/profiles.redb: move the
    /// db folder along with the server
    ServerKey {
        /// The profile store
        #[arg(long, default_value = ACCOUNTS)]
        accounts: PathBuf,
    },
    /// Print the sign-in public key, for the launcher's settings
    AuthKey {
        /// The profile store
        #[arg(long, default_value = ACCOUNTS)]
        accounts: PathBuf,
    },
    /// List the player profiles this server has seen
    Profiles {
        /// The profile store
        #[arg(long, default_value = ACCOUNTS)]
        accounts: PathBuf,
    },
    /// Check streamed assets: a resource against the server's rules, or a folder of game files
    #[command(subcommand)]
    Asset(AssetCommand),
    /// Pick the mods every player of this server has, in mods.toml: files for the game, or
    /// programs. Mods come from GitHub, GitLab, Codeberg, a Keystone mod.json, PortWatch, Vice
    /// Mods, or this server's own folder
    #[command(subcommand)]
    Mod(ModCommand),
    /// List who is on a running server, without taking a seat
    Inspect {
        /// The server's address
        #[arg(long, default_value = DEFAULT_ADDRESS)]
        server: SocketAddr,
        /// The server's key (what its server-key prints); needed for a server on another PC
        #[arg(long)]
        server_key: Option<Fingerprint>,
    },
    /// Join a development server on this PC as headless players that stand, walk, replay a
    /// recorded path or sit in a vehicle: testing without a second person. The server needs
    /// `development = true` under [server]; a bot never uses a license key or an account
    Bot(BotOptions),
    /// Run the anti-cheat's library: only the server itself starts this
    #[command(hide = true)]
    GuardHost {
        /// The library's file
        library: PathBuf,
    },
    /// Check an occlusion map the way the server checks one at start; with `--version`, print
    /// the description the portal publishes with it
    OcclusionMap {
        /// The map's file (`occlusion.rvo`)
        file: PathBuf,
        /// The version to publish it as
        #[arg(long)]
        version: Option<u64>,
    },
}

#[derive(Args, Debug)]
pub(crate) struct BotOptions {
    /// The server's address: a development server on this PC
    #[arg(long, default_value = DEFAULT_ADDRESS)]
    pub(crate) server: SocketAddr,
    /// The bot's name; with --count above 1 each gets a number after it (bot1, bot2, ...)
    #[arg(long, default_value = "bot")]
    pub(crate) name: String,
    /// How many bots join
    #[arg(long, default_value_t = 1)]
    pub(crate) count: usize,
    /// How long they stay, in seconds; without it, until Ctrl+C
    #[arg(long)]
    pub(crate) seconds: Option<u64>,
    /// Where a bot is until the server spawns it, as x,y,z in metres
    #[arg(long, value_parser = parse_place, allow_hyphen_values = true)]
    pub(crate) at: Option<[f32; 3]>,
    /// Walk a loop of 10 m that starts where the bot was put
    #[arg(long, group = "plan")]
    pub(crate) walk: bool,
    /// Replay a recorded path over and over: a CSV file of seconds,x,y,z,heading, and what it does (jump, aim, swim and more) when wanted
    #[arg(long, group = "plan")]
    pub(crate) path: Option<PathBuf>,
    /// Play the path from where the bot was put, not where it was recorded
    #[arg(long, requires = "path")]
    pub(crate) from_spawn: bool,
    /// Go to this shared vehicle (its server id) once the bot sees it, and ask for a seat
    #[arg(long, group = "plan")]
    pub(crate) vehicle: Option<u64>,
    /// The seat asked for: -1 drives, 0 and up are passengers; each further bot asks for the
    /// next one
    #[arg(
        long,
        default_value_t = 0,
        requires = "vehicle",
        allow_hyphen_values = true
    )]
    pub(crate) seat: i8,
    /// Shoot at this player (their id) while the bot sees them, with the weapon a resource gave
    /// the bot; the server judges each shot as any player's
    #[arg(long, value_name = "PLAYER")]
    pub(crate) shoot: Option<u64>,
    /// With --shoot: the seconds between two shots
    #[arg(long, default_value_t = 1.0, requires = "shoot", value_parser = parse_every)]
    pub(crate) every: f32,
    /// Speak a beep on the bot's voice, half a second on and half off, to test hearing voice
    /// alone (the server needs radius under [voice])
    #[arg(long)]
    pub(crate) tone: bool,
    /// Speak a sound file on the bot's voice, over and over with a second's pause: a mono 16-bit
    /// WAV at 48,000 samples a second (the server needs radius under [voice])
    #[arg(long, value_name = "FILE.WAV", conflicts_with = "tone")]
    pub(crate) speech: Option<PathBuf>,
    /// With --tone or --speech: say that the bot's voice may be recorded, as the game of a player who
    /// allowed it does, so that it is in recordings of players who hear it
    #[arg(long)]
    pub(crate) recordable: bool,
    /// Write down the people and cars of the streets another player's game shares near the bot
    #[arg(long, value_name = "FILE")]
    pub(crate) record_streets: Option<PathBuf>,
    /// Play such a file back as this bot's own streets, once: another game's people and cars
    /// without another game
    #[arg(long, value_name = "FILE", conflicts_with = "record_streets")]
    pub(crate) play_streets: Option<PathBuf>,
}

/// The shortest and the longest time between two shots of a bot's, in seconds.
const EVERY: std::ops::RangeInclusive<f32> = 0.05..=3600.0;

/// The seconds between two shots.
fn parse_every(text: &str) -> Result<f32, String> {
    text.trim()
        .parse::<f32>()
        .ok()
        .filter(|seconds| EVERY.contains(seconds))
        .ok_or_else(|| format!("{} to {} seconds", EVERY.start(), EVERY.end()))
}

/// `x,y,z` in metres.
fn parse_place(text: &str) -> Result<[f32; 3], String> {
    let values: Vec<f32> = text
        .split(',')
        .map(|value| value.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .map_err(|_| "a place is three numbers: x,y,z".to_owned())?;
    match values[..] {
        [x, y, z] if values.iter().all(|value| value.is_finite()) => Ok([x, y, z]),
        _ => Err("a place is three numbers: x,y,z".to_owned()),
    }
}

#[derive(Debug, Subcommand)]
pub(crate) enum AssetCommand {
    /// Run the server's rules on a resource's streamed assets without starting a server: each
    /// file's kind and size, or why the resource would not start
    Check {
        /// The resource's folder
        resource: PathBuf,
    },
    /// Count the header versions and sizes of the game files in a folder, by extension
    Survey {
        /// A folder of files extracted from your own game
        folder: PathBuf,
    },
    /// Write a copy of a metadata file (.zmt) with scalar values changed at byte offsets
    Patch {
        /// The file to copy, extracted from your own game
        source: PathBuf,
        /// The new file to write
        #[arg(long)]
        out: PathBuf,
        /// An edit: <offset>:<type>=<value>, types u8, u16, u32, i32, u64, f32 (0x1A4:f32=1.25)
        #[arg(long = "set", required = true)]
        set: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum ModCommand {
    /// Read where a mod is published, fetch and check it, and enter it in mods.toml with the
    /// version it has now
    Add(AddOptions),
    /// Check every mod as a start of the server does, and look for newer versions
    Check(ServeOptions),
    /// Take a mod's newest version, or the one named; without an id, every mod's newest
    Update {
        /// The mod's id in mods.toml
        id: Option<String>,
        /// The version to take
        #[arg(long, requires = "id")]
        version: Option<String>,
        #[command(flatten)]
        options: ServeOptions,
    },
    /// Take a mod out of mods.toml
    Remove {
        /// The mod's id in mods.toml
        id: String,
        #[command(flatten)]
        options: ServeOptions,
    },
}

#[derive(Args, Debug)]
pub(crate) struct AddOptions {
    /// Where it is: github:owner/name, gitlab:, codeberg:, keystone:, portwatch:id,
    /// vicemods:owner/name, a page's address, or own
    pub(crate) address: String,
    /// Its name in mods.toml; made from the address without it
    #[arg(long)]
    pub(crate) id: Option<String>,
    /// The version to take instead of the newest
    #[arg(long)]
    pub(crate) version: Option<String>,
    /// Which file of the release, when it has several
    #[arg(long)]
    pub(crate) file: Option<String>,
    /// A copy in this server's folder (for own, and for what the server cannot fetch itself)
    #[arg(long)]
    pub(crate) path: Option<String>,
    /// Another https address players may fetch it from, or server
    #[arg(long)]
    pub(crate) second: Option<String>,
    /// Its licence, when its page does not tell
    #[arg(long)]
    pub(crate) license: Option<String>,
    /// You made it, or its creator allowed you to hand it on
    #[arg(long)]
    pub(crate) permission: bool,
    #[command(flatten)]
    pub(crate) options: ServeOptions,
}

#[derive(Args, Debug, Default)]
pub(crate) struct ServeOptions {
    /// The .toml file to read instead of server.toml; its folder holds resources and db
    #[arg(long)]
    pub(crate) config: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("romevi-server").chain(args.iter().copied()))
    }

    #[test]
    fn the_command_line_takes_only_the_subcommands_and_their_options() {
        assert!(parse(&[]).unwrap().command.is_none());
        match parse(&["serve", "--config", "x.toml"]).unwrap().command {
            Some(Command::Serve(options)) => {
                assert_eq!(options.config, Some(PathBuf::from("x.toml")));
            }
            other => panic!("{other:?}"),
        }
        match parse(&["serve"]).unwrap().command {
            Some(Command::Serve(options)) => assert_eq!(options.config, None),
            other => panic!("{other:?}"),
        }
        match parse(&["check", "--config", "x.toml"]).unwrap().command {
            Some(Command::Check(options)) => {
                assert_eq!(options.config, Some(PathBuf::from("x.toml")));
            }
            other => panic!("{other:?}"),
        }
        match parse(&["init"]).unwrap().command {
            Some(Command::Init { directory }) => assert_eq!(directory, PathBuf::from(".")),
            other => panic!("{other:?}"),
        }
        match parse(&["inspect"]).unwrap().command {
            Some(Command::Inspect { server, server_key }) => {
                assert_eq!(server, DEFAULT_ADDRESS.parse::<SocketAddr>().unwrap());
                assert_eq!(server.to_string(), "127.0.0.1:46060");
                assert!(server_key.is_none());
            }
            other => panic!("{other:?}"),
        }
        let key = "ab".repeat(32);
        match parse(&[
            "inspect",
            "--server",
            "203.0.113.5:46060",
            "--server-key",
            &key,
        ])
        .unwrap()
        .command
        {
            Some(Command::Inspect { server_key, .. }) => {
                assert_eq!(server_key.map(|k| k.to_string()), Some(key.clone()));
            }
            other => panic!("{other:?}"),
        }
        assert!(parse(&["inspect", "--server-key", "not-a-key"]).is_err());
        match parse(&["bot"]).unwrap().command {
            Some(Command::Bot(options)) => {
                assert_eq!(options.server.to_string(), "127.0.0.1:46060");
                assert_eq!((options.name.as_str(), options.count), ("bot", 1));
                assert!(!options.recordable, "only when it is asked for");
                assert!(!options.walk && options.path.is_none() && options.vehicle.is_none());
            }
            other => panic!("{other:?}"),
        }
        match parse(&[
            "bot",
            "--count",
            "3",
            "--seconds",
            "60",
            "--at",
            "-10.5,2,30",
            "--vehicle",
            "1048576",
            "--seat",
            "-1",
        ])
        .unwrap()
        .command
        {
            Some(Command::Bot(options)) => {
                assert_eq!(options.at, Some([-10.5, 2.0, 30.0]));
                assert_eq!((options.vehicle, options.seat), (Some(1_048_576), -1));
                assert_eq!((options.count, options.seconds), (3, Some(60)));
            }
            other => panic!("{other:?}"),
        }
        // One plan at a time; the path's and the seat's options need theirs.
        assert!(parse(&["bot", "--walk", "--path", "a.csv"]).is_err());
        assert!(parse(&["bot", "--walk", "--vehicle", "1048576"]).is_err());
        assert!(parse(&["bot", "--from-spawn"]).is_err());
        assert!(parse(&["bot", "--seat", "1"]).is_err());
        assert!(parse(&["bot", "--at", "1,2"]).is_err());
        assert!(parse(&["bot", "--license-key", "x"]).is_err());
        // The built-in character screen went, and its export command with it.
        assert!(parse(&["export-resource", "character"]).is_err());
        assert!(matches!(
            parse(&["asset", "check", "resources/garage"])
                .unwrap()
                .command,
            Some(Command::Asset(AssetCommand::Check { .. }))
        ));
        assert!(parse(&["asset", "survey", "extracted"]).is_ok());
        assert!(
            parse(&[
                "asset",
                "patch",
                "a.zmt",
                "--out",
                "b.zmt",
                "--set",
                "0x20:f32=1"
            ])
            .is_ok()
        );
        assert!(parse(&["asset", "patch", "a.zmt", "--out", "b.zmt"]).is_err());
        assert!(parse(&["asset"]).is_err());
        for accounts in ["server-key", "auth-key", "profiles"] {
            assert!(parse(&[accounts]).is_ok(), "{accounts}");
            assert!(
                parse(&[accounts, "--accounts", "other.redb"]).is_ok(),
                "{accounts}"
            );
        }
        // Settings are in server.toml, not options.
        for refused in [
            &["serve", "--listen", "0.0.0.0:1"][..],
            &["serve", "--capacity", "4"],
            &["serve", "--voice-radius", "30"],
            &["serve", "--directory", "."],
            &["serve", "--name", "x"],
            &["inspect", "--name", "old-script"],
            &["directory"],
            &["+exec", "server.toml"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }
}
