// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The command line: every setting is a relay.cfg line, so the program takes only commands.
use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// The relay's configuration file, beside the program or in the folder it runs in.
pub(crate) const CONFIG: &str = "relay.cfg";

/// Every setting is a relay.cfg line: the program itself takes only these commands.
#[derive(Debug, Parser)]
#[command(
    name = "romevi-relay",
    version,
    about = "A relay for a ROME VI server: players connect here, the server connects out to it"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Write a starter relay.cfg with a new secret (a file already there is left alone), and
    /// print the two lines the game server's server.cfg needs
    Init {
        /// The relay's folder
        #[arg(long, default_value = ".")]
        directory: PathBuf,
    },
    /// Print a new secret, for a relay.cfg written by hand
    Secret,
    /// Run the relay from relay.cfg (also what running with no command does)
    Serve {
        /// relay.cfg; by default the one in this folder, else the one beside the program
        #[arg(long)]
        config: Option<PathBuf>,
    },
}
