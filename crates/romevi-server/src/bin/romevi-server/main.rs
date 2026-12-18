// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0
//! The dedicated server's program: `romevi-server` and its commands.
mod bot;
mod cli;
mod development;
mod inspect;
mod keys;
mod serve;
mod tone;
mod updates;

use anyhow::Result;
use clap::Parser;
use romevi_server::config::Settings;

use cli::{AssetCommand, Cli, Command, ServeOptions};
use inspect::inspect;
use keys::{open_accounts, server_identity};
use serve::serve;

fn main() -> Result<()> {
    match Cli::parse().command {
        None => serve(ServeOptions::default()),
        Some(Command::Serve(options)) => serve(options),
        Some(Command::Init { directory }) => {
            for path in Settings::initialize(&directory)? {
                println!("Created {}", path.display());
            }
            println!("Review server.cfg, then run romevi-server from this folder.");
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
        Some(Command::ExportResource { name, resources }) => {
            for path in romevi_server::builtin::export(&name, &resources)? {
                println!("Wrote {}", path.display());
            }
            println!(
                "The copy in {} now runs in place of the built-in one.",
                resources.join(&name).display()
            );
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
        Some(Command::Bot(options)) => bot::run(options),
    }
}
