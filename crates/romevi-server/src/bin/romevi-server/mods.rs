// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `mod`: the server's mods, picked and checked without starting it.
use std::path::{Path, PathBuf};

use anyhow::Result;
use romevi_server::identity::auth::portal::DEFAULT_PORTAL;
use romevi_server::mods::tool::{Add, Tool};

use crate::cli::{ModCommand, ServeOptions};
use crate::serve::config_file;

/// Does `command` and prints what came of it.
pub(crate) fn run(command: ModCommand) -> Result<()> {
    let said = match command {
        ModCommand::Add(add) => {
            let folder = folder(add.options)?;
            Tool::new(&folder, DEFAULT_PORTAL).add(Add {
                address: add.address,
                id: add.id,
                version: add.version,
                file: add.file,
                path: add.path,
                second: add.second,
                license: add.license,
                permission: add.permission,
            })?
        }
        ModCommand::Check(options) => Tool::new(&folder(options)?, DEFAULT_PORTAL).check()?,
        ModCommand::Update {
            id,
            version,
            options,
        } => {
            let folder = folder(options)?;
            Tool::new(&folder, DEFAULT_PORTAL).update(id.as_deref(), version.as_deref())?
        }
        ModCommand::Remove { id, options } => {
            Tool::new(&folder(options)?, DEFAULT_PORTAL).remove(&id)?
        }
    };
    print!("{said}");
    Ok(())
}

/// The server's folder: where its server.toml is.
fn folder(options: ServeOptions) -> Result<PathBuf> {
    let config = config_file(options)?;
    Ok(config.parent().map(Path::to_path_buf).unwrap_or_default())
}
