// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server keeps, seen from the command line and at its start: `backup`, `database move`,
//! and the backup a running server was told to restore.
use anyhow::{Context, Result, bail};
use romevi_server::{
    config::Settings,
    store::{
        backups::{self, Backups, Kind, Live, Places},
        database::{Options, mover},
    },
};
use std::{path::Path, sync::Arc};

use crate::{
    cli::{BackupCommand, ServeOptions},
    serve::{config_file, load_settings},
};

/// The resources' database as the settings describe it.
pub(crate) fn database(settings: &Settings) -> Result<Options> {
    Options::read(
        &settings.convars,
        settings.database_password.clone(),
        (&settings.config_directory, &settings.script_database),
    )
}

/// Where the server's files are.
pub(crate) fn places(settings: &Settings) -> Places {
    let data = settings.script_database.parent();
    Places {
        profiles: settings.accounts.clone(),
        world: settings.world_database.clone(),
        scripts: settings.script_database.clone(),
        files: data.unwrap_or(Path::new(".")).join(backups::FILES_FOLDER),
    }
}

/// The backups of a server that is stopped.
fn stopped(settings: &Settings) -> Result<Arc<Backups>> {
    let places = places(settings);
    let live = Live::stopped(&places);
    let folder = backups::settings::folder(&settings.convars, &settings.config_directory);
    let backups = Backups::new(folder, places, database(settings)?, live);
    backups.set_keep(backups::settings::keep(&settings.convars));
    Ok(backups)
}

/// At the start, before anything is opened: restores the backup that was asked for, if one was.
pub(crate) fn restore_noted(settings: &Settings) -> Result<()> {
    backups::restore_noted(&*stopped(settings)?);
    Ok(())
}

/// `backup ...`: with the server stopped.
pub(crate) fn backup(command: BackupCommand, options: ServeOptions) -> Result<()> {
    let settings = load_settings(&config_file(options)?)?;
    let backups = stopped(&settings)?;
    match command {
        BackupCommand::Now { note } => {
            let made = backups.make_now(Kind::Manual, &note.join(" ")).context(
                "no backup was made (while the server runs, use its console: backup now)",
            )?;
            for what in &made.left_out {
                println!("Not in the backup: {what}");
            }
            println!("{}", line(&made));
        }
        BackupCommand::List => {
            let list = backups.list()?;
            if list.is_empty() {
                println!("There is no backup in {}", backups.folder().display());
            }
            for backup in &list {
                println!("{}", line(backup));
            }
        }
        BackupCommand::Check { name } => {
            println!("Whole: {}", line(&backups.check(&name)?));
        }
        BackupCommand::Remove { name } => {
            backups.remove(&name)?;
            println!("Removed {name}");
        }
        BackupCommand::Restore { name } => {
            let restored =
                backups::restore_now(&backups, &name).context("the backup was not restored")?;
            println!("Restored {}", line(&restored));
        }
    }
    Ok(())
}

fn line(backup: &backups::Backup) -> String {
    format!(
        "{}  {}, {} tables with {} rows ({})  {}",
        backup.name,
        backups::size(backup.bytes),
        backup.tables,
        backup.rows,
        backup.database,
        backup.note
    )
}

/// `database move`: the resources' tables from SQLite to the database the settings name.
pub(crate) fn move_tables(options: ServeOptions) -> Result<()> {
    let settings = load_settings(&config_file(options)?)?;
    let database = database(&settings)?;
    if (Live::stopped(&places(&settings)).profiles)().is_err() {
        bail!("the server is running: stop it first, so that nothing changes on the way");
    }
    let moved = mover::move_tables(&database, &mut |step| println!("{step}"))?;
    if moved.tables.is_empty() {
        println!("The SQLite file has no tables of resources: there is nothing to move.");
        return Ok(());
    }
    for what in &moved.left_out {
        println!("Not moved, make it yourself if you need it: {what}");
    }
    let rows: u64 = moved.tables.iter().map(|(_, rows)| rows).sum();
    println!(
        "Moved {} tables with {rows} rows to {}. {} is as it was: `Storage` stays in it, and its tables are not used any more.",
        moved.tables.len(),
        database.place(),
        database.file.display()
    );
    Ok(())
}
