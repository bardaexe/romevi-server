// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The command line: every setting is a server.cfg line, so the program takes only commands.
use clap::{Args, Parser, Subcommand};
use romevi_quic::Fingerprint;
use romevi_session::DEFAULT_ADDRESS;
use std::{net::SocketAddr, path::PathBuf};

/// Where the profile store is, seen from the server's folder.
pub(crate) const ACCOUNTS: &str = "db/profiles.redb";

/// Every setting is a server.cfg line: the program itself takes only these commands.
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
    /// Write a starter server.cfg and permissions.cfg; files already there are left alone
    Init {
        /// The server's folder
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Run the server from server.cfg in this folder, or the one beside the program (also what
    /// running with no command does). server.cfg needs the server's license key from the portal
    Serve(ServeOptions),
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
    /// List who is on a running server, without taking a seat
    Inspect {
        /// The server's address
        #[arg(long, default_value = DEFAULT_ADDRESS)]
        server: SocketAddr,
        /// The server's key (what its server-key prints); needed for a server on another PC
        #[arg(long)]
        server_key: Option<Fingerprint>,
    },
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

#[derive(Args, Debug, Default)]
pub(crate) struct ServeOptions {
    /// The .cfg file to run instead of server.cfg; its folder holds resources and db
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
        match parse(&["serve", "--config", "x.cfg"]).unwrap().command {
            Some(Command::Serve(options)) => {
                assert_eq!(options.config, Some(PathBuf::from("x.cfg")));
            }
            other => panic!("{other:?}"),
        }
        match parse(&["serve"]).unwrap().command {
            Some(Command::Serve(options)) => assert_eq!(options.config, None),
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
        // Settings are server.cfg lines, not options.
        for refused in [
            &["serve", "--listen", "0.0.0.0:1"][..],
            &["serve", "--capacity", "4"],
            &["serve", "--voice-radius", "30"],
            &["serve", "--directory", "."],
            &["serve", "--name", "x"],
            &["inspect", "--name", "old-script"],
            &["directory"],
            &["+exec", "server.cfg"],
        ] {
            assert!(parse(refused).is_err(), "{refused:?}");
        }
    }
}
