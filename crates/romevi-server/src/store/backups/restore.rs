// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Putting a backup back, while the server is stopped or before it opened anything. Which one is
//! noted in `db/restore.json` until it is done, so that a start that was cut off goes on with it.
//!
//! The order: the backup is checked; what is there now is backed up (`before-restore`); the
//! files are unpacked beside the server's; the tables of a MySQL, MariaDB or PostgreSQL database
//! are replaced; the files change places. When a step fails, everything is as it was before.
//!
//! A server that dies in the middle of it is started again by whatever keeps it running, and
//! begins again. That is counted: after [`MAX_TRIES`] it gives up, and puts back the copy of what
//! was there before.

use super::{Backup, Backups, Kind, Places, archive::Archive, local, remote};
use anyhow::{Context, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::{io::ErrorKind, path::PathBuf};

const NOTE: &str = "restore.json";
/// How often a restore is begun before it is given up.
const MAX_TRIES: u32 = 3;

/// What `db/restore.json` says.
#[derive(Debug, Serialize, Deserialize)]
struct Note {
    name: String,
    /// The copy made of what was there, once it is.
    #[serde(default)]
    before: Option<String>,
    /// How often it was begun.
    #[serde(default)]
    tries: u32,
    /// Whether this is that copy being put back, after a restore that did not succeed.
    #[serde(default)]
    back: bool,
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
    let note = Note {
        name: name.to_owned(),
        // One that was cut off left what is there now in parts: the copy it made stays the one
        // to go back to.
        before: read(places).and_then(|note| note.before),
        tries: 0,
        back: false,
    };
    write(places, &note)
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
    unused(backups)?;
    // Checked before anything is noted: a wrong name changes nothing.
    backups.restore_at_next_start(name)?;
    let done = attempt(backups);
    backups.cancel_restore()?;
    done
}

/// At the server's start, before it opens anything: puts back the backup that was asked for, if
/// one was. When that fails, the server starts with what it has, and the log says so. An error,
/// with the backup still noted, when a server runs on these files: this one cannot start.
pub fn restore_noted(backups: &Backups) -> anyhow::Result<()> {
    if backups.state().restore.is_none() {
        return Ok(());
    }
    unused(backups)?;
    match attempt(backups) {
        Ok(backup) => info!(
            "server",
            "the backup {} is back in place: {} tables with {} rows",
            backup.name,
            backup.tables,
            backup.rows
        ),
        Err(error) => error!(
            "server",
            "THE BACKUP WAS NOT RESTORED. The server starts with the data it had, unless this says otherwise: {error:#}"
        ),
    }
    if let Err(error) = backups.cancel_restore() {
        error!(
            "server",
            "the next start would restore the backup again: {error:#}"
        );
    }
    Ok(())
}

/// An error when a server runs on these files.
fn unused(backups: &Backups) -> anyhow::Result<()> {
    (backups.live.profiles)().map(drop)
}

/// Restores the backup that is noted, or gives up.
fn attempt(backups: &Backups) -> anyhow::Result<Backup> {
    let mut note = read(&backups.places).context("which backup to restore")?;
    note.tries += 1;
    write(&backups.places, &note)?;
    let done = match note.tries > MAX_TRIES {
        true => Err(anyhow!(
            "the server stopped in the middle of it {MAX_TRIES} times, so it is given up"
        )),
        false => carry_out(backups, &mut note),
    };
    let Err(error) = done else { return done };
    // A first try undid what it did itself. After one that was cut off there may be parts.
    match note.before {
        Some(before) if note.back => Err(error.context(format!(
            "the data may be in parts: all of it is in the backup {before}"
        ))),
        Some(before) if note.tries > 1 => Err(go_back(backups, before, error)),
        _ => Err(error),
    }
}

/// Puts back the copy `before` of what was there; `error` is why.
fn go_back(backups: &Backups, before: String, error: anyhow::Error) -> anyhow::Error {
    warn!(
        "server",
        "the restore did not succeed ({error:#}); going back to {before}, the backup of what was there"
    );
    let mut note = Note {
        name: before.clone(),
        before: Some(before.clone()),
        tries: 1,
        back: true,
    };
    let done = write(&backups.places, &note).and_then(|()| carry_out(backups, &mut note));
    match done {
        Ok(_) => error.context(format!(
            "everything is as it was, from the backup {before}"
        )),
        Err(second) => error.context(format!(
            "the data may be in parts, and going back failed too ({second:#}): all of it is in the backup {before}"
        )),
    }
}

fn carry_out(backups: &Backups, note: &mut Note) -> anyhow::Result<Backup> {
    let places = &backups.places;
    info!("server", "restoring the backup {}", note.name);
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
            write(places, note)?;
            made.name
        }
    };
    let mut archive = backups.opened(&backup.name)?;
    let files = local::unpack(&mut archive, places, backups.reserve())?;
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
