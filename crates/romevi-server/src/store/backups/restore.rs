// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Putting a backup back, while the server is stopped or before it opened anything. Which one is
//! noted in `db/restore.json` until it is done, so that a start that was cut off goes on with it.
//!
//! The order: the backup is checked; what is there now is backed up (`before-restore`); the
//! files are unpacked beside the server's; the tables of a MySQL, MariaDB or PostgreSQL database
//! are replaced; the files change places. When a step fails, everything is as it was before.

use super::{Backup, Backups, Kind, Places, archive::Archive, local, remote};
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::{io::ErrorKind, path::PathBuf};

const NOTE: &str = "restore.json";

/// What `db/restore.json` says.
#[derive(Debug, Serialize, Deserialize)]
struct Note {
    name: String,
    /// The copy made of what was there, once it is.
    #[serde(default)]
    before: Option<String>,
}

fn path(places: &Places) -> PathBuf {
    places.folder().join(NOTE)
}

fn read(places: &Places) -> Option<Note> {
    let bytes = std::fs::read(path(places)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write(places: &Places, note: &Note) -> anyhow::Result<()> {
    let path = path(places);
    let whole = path.with_extension("json.part");
    std::fs::write(&whole, serde_json::to_vec(note)?)
        .and_then(|()| std::fs::rename(&whole, &path))
        .with_context(|| path.display().to_string())
}

/// The backup the next start puts back.
pub(super) fn noted(places: &Places) -> Option<String> {
    read(places).map(|note| note.name)
}

pub(super) fn note(places: &Places, name: &str) -> anyhow::Result<()> {
    let name = name.to_owned();
    write(places, &Note { name, before: None })
}

pub(super) fn forget(places: &Places) -> anyhow::Result<()> {
    match std::fs::remove_file(path(places)) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(error).with_context(|| path(places).display().to_string())
        }
        _ => Ok(()),
    }
}

/// Puts the backup `name` back now. The server is stopped, and nothing of it is open.
pub fn restore_now(backups: &Backups, name: &str) -> anyhow::Result<Backup> {
    // Checked before anything is noted: a wrong name changes nothing.
    backups.restore_at_next_start(name)?;
    let done = carry_out(backups);
    backups.cancel_restore()?;
    done
}

/// At the server's start, before it opens anything: puts back the backup that was asked for, if
/// one was. When that fails, the server starts with what it has, and the log says so.
pub fn restore_noted(backups: &Backups) {
    if backups.state().restore.is_none() {
        return;
    }
    match carry_out(backups) {
        Ok(backup) => info!(
            "server",
            "the backup {} is back in place: {} tables with {} rows",
            backup.name,
            backup.tables,
            backup.rows
        ),
        Err(error) => error!(
            "server",
            "THE BACKUP WAS NOT RESTORED, and the server starts with the data it had: {error:#}"
        ),
    }
    if let Err(error) = backups.cancel_restore() {
        error!(
            "server",
            "the next start would restore the backup again: {error:#}"
        );
    }
}

fn carry_out(backups: &Backups) -> anyhow::Result<Backup> {
    let places = &backups.places;
    let mut note = read(places).context("which backup to restore")?;
    info!("server", "restoring the backup {}", note.name);
    // An error when a server runs on these files.
    drop((backups.live.profiles)()?);
    let backup = backups.check(&note.name)?;
    backups.fits(&backup)?;
    // A start that was cut off made it already, and what is there now may be in parts.
    let before = match note.before.clone() {
        Some(before) => before,
        None => {
            let why = format!("before {} was restored", backup.name);
            let made = backups.make_now(Kind::BeforeRestore, &why);
            let made = made.context("the copy of what is there now")?;
            note.before = Some(made.name.clone());
            write(places, &note)?;
            made.name
        }
    };
    let mut archive = backups.opened(&backup.name)?;
    let files = local::unpack(&mut archive, places)?;
    let tables = remote::is_in(&archive);
    if tables && let Err(error) = remote::restore(&backups.database, &mut archive) {
        // PostgreSQL undid it by itself.
        let undone = backups.database.kind == crate::store::database::Kind::Postgres;
        return Err(match undone {
            true => error,
            false => undo_tables(backups, &before, error),
        });
    }
    if let Err(error) = files.put_in_place() {
        return Err(match tables {
            true => undo_tables(backups, &before, error),
            false => error,
        });
    }
    Ok(backup)
}

/// Puts the tables back as they were, from the copy `before`; `error` is why.
fn undo_tables(backups: &Backups, before: &str, error: anyhow::Error) -> anyhow::Error {
    let undo = || -> anyhow::Result<()> {
        let mut archive: Archive = backups.opened(before)?;
        if !remote::is_in(&archive) {
            bail!("the copy {before} has no tables");
        }
        remote::restore(&backups.database, &mut archive)
    };
    match undo() {
        Ok(()) => error,
        Err(second) => error.context(format!(
            "the database's tables are changed in part, and putting them back failed too ({second:#}); all of them are in the backup {before}"
        )),
    }
}
