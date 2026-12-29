// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
//! The dedicated server's program: `romevi-server` and its commands.
#[cfg(test)]
mod amp_tests;
mod bot;
mod check;
mod cli;
mod closing;
mod data;
mod development;
mod inspect;
mod keeper;
mod keys;
mod mind;
mod occlusion;
mod orders;
mod serve;
mod shutdown;
mod tone;
mod updates;

use anyhow::Result;
use clap::Parser;
use romevi_server::config::Settings;

use cli::{AssetCommand, Cli, Command, DatabaseCommand, ServeOptions};
use inspect::inspect;
use keys::{open_accounts, server_identity};
use serve::serve;

fn main() -> Result<()> {
    let outcome = run(Cli::parse().command);
    // The log's last lines before the error, if any, is printed and the process ends.
    romevi_server::log::flush();
    outcome
}

/// Runs the command given (none: serve).
fn run(command: Option<Command>) -> Result<()> {
    match command {
        None => serve(ServeOptions::default()),
        Some(Command::Serve(options)) => serve(options),
        Some(Command::Check(options)) => check::check(options),
        Some(Command::Backup { command, options }) => data::backup(command, options),
        Some(Command::Database(DatabaseCommand::Move(options))) => data::move_tables(options),
        Some(Command::Init { directory }) => {
            for path in Settings::initialize(&directory)? {
                println!("Created {}", path.display());
            }
            println!(
                "Review server.toml, put your license key in secrets.toml, then run romevi-server from this folder."
            );
            Ok(())
        }
        Some(Command::ServerKey { accounts }) => {
            let key = {
                let profiles = open_accounts(&accounts, &[], None)?;
                server_identity(profiles.store())?.fingerprint()
            };
            println!("{key}");
            Ok(())
        }
        Some(Command::AuthKey { accounts }) => {
            let key = open_accounts(&accounts, &[], None)?.public_key();
            println!("{key}");
            Ok(())
        }
        Some(Command::Profiles { accounts }) => {
            let profiles = open_accounts(&accounts, &[], None)?.store().profiles()?;
            for profile in profiles {
                println!(
                    "{}  {:<20}  account: {}  last seen {}",
                    profile.id, profile.name, profile.account, profile.last_seen
                );
            }
            Ok(())
        }
        Some(Command::Asset(AssetCommand::Check { resource })) => {
            match romevi_server::asset_tools::check_resource(&resource) {
                Ok(text) => {
                    print!("{text}");
                    Ok(())
                }
                Err(why) => anyhow::bail!("{} would not start: {why}", resource.display()),
            }
        }
        Some(Command::Asset(AssetCommand::Patch { source, out, set })) => {
            let edits = set
                .iter()
                .map(|text| romevi_server::asset_tools::parse_edit(text))
                .collect::<Result<Vec<_>, String>>()
                .map_err(anyhow::Error::msg)?;
            let said = romevi_server::asset_tools::patch_file(&source, &out, &edits)
                .map_err(anyhow::Error::msg)?;
            for line in said {
                println!("{line}");
            }
            println!("Wrote {}", out.display());
            Ok(())
        }
        Some(Command::Asset(AssetCommand::Survey { folder })) => {
            let found = romevi_server::asset_tools::survey(&folder)?;
            print!("{}", romevi_server::asset_tools::survey_text(&found));
            Ok(())
        }
        Some(Command::Inspect { server, server_key }) => inspect(server, server_key),
        Some(Command::GuardHost { library }) => Ok(romevi_server::guard::run_host(&library)?),
        Some(Command::Bot(options)) => bot::run(options),
        Some(Command::OcclusionMap { file, version }) => occlusion::occlusion_map(&file, version),
    }
}
