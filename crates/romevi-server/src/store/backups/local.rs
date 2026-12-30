// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's own files in a backup: the profiles, the world, the resources' SQLite file and
//! the resources' files. Each database is copied as it is at one moment while the server goes on
//! using it, and the copy is opened and looked through before it counts.

use super::{
    archive::{Archive, Writing},
    private, room,
};
use anyhow::{Context, ensure};
use rusqlite::{Connection, OpenFlags};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

/// What the names of the entries here begin with.
const LOCAL: &str = "db/";
/// The entries of the databases.
const PROFILES: &str = "db/profiles.redb";
const WORLD: &str = "db/world.sqlite";
const SCRIPTS: &str = "db/framework.sqlite";
/// Where a copy made before a restore has a damaged database.
const DAMAGED: &str = "damaged/";
/// The folder of the resources' files.
const FILES: &str = "db/files/";
/// How long a database another connection writes to is waited for.
const BUSY: Duration = Duration::from_secs(10);

/// Where the server's files are.
#[derive(Clone, Debug)]
pub struct Places {
    pub profiles: PathBuf,
    pub world: PathBuf,
    pub scripts: PathBuf,
    /// The folder of the resources' files.
    pub files: PathBuf,
}

impl Live {
    /// For a server that is stopped, or has not opened anything: its files are read as they are.
    /// It is an error when a server has them open.
    pub fn stopped(places: &Places) -> Self {
        let profiles = places.profiles.clone();
        Self {
            profiles: Box::new(move || crate::store::accounts::read_closed(&profiles)),
            flush_world: Box::new(|| {}),
        }
    }
}

impl Places {
    /// The size of the largest database: each is copied beside the backup on its way into it.
    pub(super) fn largest(&self) -> u64 {
        let files = [&self.profiles, &self.world, &self.scripts];
        let sizes = files.map(|file| std::fs::metadata(file).map_or(0, |meta| meta.len()));
        sizes.into_iter().max().unwrap_or_default()
    }

    /// The memory a backup takes at least: the profiles at one moment, and what reading and writing takes.
    pub(super) fn memory(&self) -> u64 {
        let profiles = std::fs::metadata(&self.profiles).map_or(0, |meta| meta.len());
        profiles.saturating_add(room::WORKING_MEMORY)
    }

    /// The folder of the databases.
    pub(super) fn folder(&self) -> &Path {
        self.profiles.parent().unwrap_or(Path::new("."))
    }
}

/// What a backup of a running server asks it for.
pub struct Live {
    /// The profile store's bytes as they are now; none when there is no store.
    pub profiles: Box<dyn Fn() -> anyhow::Result<Option<Vec<u8>>> + Send + Sync>,
    /// Brings to the world file what is still on its way there.
    pub flush_world: Box<dyn Fn() + Send + Sync>,
}

/// Puts the server's files into `out`; `scratch` is an empty folder for copies on the way. A
/// damaged database is an error, or with `damaged` is kept as it is and named there. How many
/// tables and rows the resources' SQLite file has.
pub(super) fn save(
    (places, live): (&Places, &Live),
    scratch: &Path,
    out: &mut Writing,
    mut damaged: Option<&mut Vec<String>>,
) -> anyhow::Result<(u64, u64)> {
    // Puts the copy in, if there is a sound one.
    let mut keep = |out: &mut Writing, entry: &str, (path, copy): (&Path, &Path), copied| {
        let kept = match (copied, &mut damaged) {
            (Ok(()), _) => out.file(entry, copy).map(|()| true),
            (Err(error), Some(damaged)) => {
                damaged.push(format!(
                    "{entry}, which is damaged ({error:#}) and is in {DAMAGED} as it was"
                ));
                let name = entry.trim_start_matches(LOCAL);
                out.file(&format!("{DAMAGED}{name}"), path).map(|()| false)
            }
            (Err(error), None) => Err(error),
        };
        remove_any(copy)?;
        kept
    };
    if let Some(bytes) = (live.profiles)()? {
        let copy = scratch.join("profiles.redb");
        std::fs::write(&copy, bytes)?;
        keep(out, PROFILES, (&places.profiles, &copy), sound(&copy))?;
    }
    (live.flush_world)();
    let mut counted = (0, 0);
    for (entry, path) in [(WORLD, &places.world), (SCRIPTS, &places.scripts)] {
        if !path.is_file() {
            continue;
        }
        let copy = scratch.join("copy.sqlite");
        let copied = copy_sqlite(path, &copy);
        let copied = copied.with_context(|| format!("copying {}", path.display()));
        let copied = copied.and_then(|()| {
            if entry == SCRIPTS {
                counted = count(&copy)?;
            }
            Ok(())
        });
        keep(out, entry, (path, &copy), copied)?;
    }
    for (name, path) in files(&places.files, FILES)? {
        match std::fs::symlink_metadata(&path) {
            Ok(_) => out.file(&name, &path)?,
            // A resource deleted it meanwhile.
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
        }
    }
    Ok(counted)
}

/// Whether a copy of the profiles can be read. Opening it finishes the change that may have been
/// under way. It is read in small pieces: with the database's own idea of a cache it could take 1 GiB.
fn sound(copy: &Path) -> anyhow::Result<()> {
    let whole = redb::Database::builder()
        .set_cache_size(crate::store::accounts::CACHE_BYTES)
        .open(copy)
        .map_err(anyhow::Error::from)
        .and_then(|mut opened| Ok(opened.check_integrity()?));
    whole.map(drop).context("the copy of the profiles")
}

/// A whole copy of a SQLite database that may be in use, checked.
fn copy_sqlite(from: &Path, to: &Path) -> anyhow::Result<()> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
    let db = Connection::open_with_flags(from, flags)?;
    db.busy_timeout(BUSY)?;
    let to_text = to.to_str().context("the backup folder's path")?;
    db.execute("VACUUM INTO ?1", [to_text])?;
    let copy = Connection::open_with_flags(to, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let said: String = copy.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
    ensure!(said == "ok", "the database is damaged: {said}");
    Ok(())
}

/// The tables of the resources in a SQLite file, and all their rows.
fn count(path: &Path) -> anyhow::Result<(u64, u64)> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let names: Vec<String> = db
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' AND name <> 'resource_kvp' AND sql NOT LIKE 'CREATE VIRTUAL%'",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let mut rows = 0;
    for name in &names {
        let sql = format!("SELECT COUNT(*) FROM \"{}\"", name.replace('"', "\"\""));
        rows += db
            .query_row(&sql, [], |row| row.get::<_, i64>(0))?
            .unsigned_abs();
    }
    Ok((names.len() as u64, rows))
}

/// Every file in `folder` and below, with its entry's name; links are left out.
fn files(folder: &Path, prefix: &str) -> anyhow::Result<Vec<(String, PathBuf)>> {
    let mut list = Vec::new();
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(list),
        Err(error) => return Err(error).with_context(|| folder.display().to_string()),
    };
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let name = format!("{prefix}{}", name.to_str().context("a file's name")?);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            list.extend(files(&entry.path(), &format!("{name}/"))?);
        } else if kind.is_file() {
            list.push((name, entry.path()));
        }
    }
    list.sort();
    Ok(list)
}

/// Files unpacked beside the server's, to take their place.
pub(super) struct Unpacked {
    folder: PathBuf,
    /// The new file or folder, and whose place it takes.
    parts: Vec<(PathBuf, PathBuf)>,
}

/// Unpacks the server's files of `from` beside its own (on the same disk, so that they only have
/// to be renamed), each compared with its hash on the way.
pub(super) fn unpack(
    from: &mut Archive,
    places: &Places,
    reserve: u64,
) -> anyhow::Result<Unpacked> {
    let folder = places.folder().join("restore.tmp");
    remove_any(&folder)?;
    room::ensure(places.folder(), from.holds(LOCAL), reserve)?;
    private::folder(&folder)?;
    let names: Vec<String> = from.names().map(str::to_owned).collect();
    let mut parts = Vec::new();
    for (entry, target) in [
        (PROFILES, &places.profiles),
        (WORLD, &places.world),
        (SCRIPTS, &places.scripts),
    ] {
        if names.iter().any(|name| name == entry) {
            let new = folder.join(entry);
            from.unpack(entry, &new)?;
            parts.push((new, target.clone()));
        }
    }
    let files = folder.join(FILES);
    private::folder(&files)?;
    for name in names.iter().filter(|name| name.starts_with(FILES)) {
        from.unpack(name, &folder.join(name))?;
    }
    parts.push((files, places.files.clone()));
    Ok(Unpacked { folder, parts })
}

impl Unpacked {
    /// Puts the unpacked files in place; when one cannot be, all are as before.
    pub(super) fn put_in_place(self) -> anyhow::Result<()> {
        /// What SQLite keeps beside a database: it goes away with it, or the new database would
        /// be read together with the old one's changes. The database itself is the last.
        const WITH_IT: [&str; 3] = ["-wal", "-shm", ""];
        let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
        for (new, target) in &self.parts {
            let put = WITH_IT
                .iter()
                .try_for_each(|suffix| {
                    let from = beside(target, suffix);
                    let old = beside(&beside(target, OLD), suffix);
                    remove_any(&old)?;
                    if from.exists() {
                        std::fs::rename(&from, &old)?;
                    }
                    done.push((old, from));
                    Ok(())
                })
                .and_then(|()| std::fs::rename(new, target));
            if let Err(error) = put {
                put_back(&done);
                return Err(error).with_context(|| format!("replacing {}", target.display()));
            }
        }
        for (old, _) in &done {
            let _ = remove_any(old);
        }
        let _ = remove_any(&self.folder);
        Ok(())
    }
}

/// What the name of a file that was replaced ends in, until all are.
const OLD: &str = ".before-restore";

/// Renames each file back from its first name to its second.
fn put_back(done: &[(PathBuf, PathBuf)]) {
    for (old, target) in done.iter().rev() {
        let _ = remove_any(target);
        if old.exists()
            && let Err(error) = std::fs::rename(old, target)
        {
            error!(
                "server",
                "{} could not be put back and is in {}: {error}",
                target.display(),
                old.display()
            );
        }
    }
}

/// `path` with `suffix` after its name.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Removes a file or a folder with all in it, if it is there.
pub(super) fn remove_any(path: &Path) -> std::io::Result<()> {
    let kind = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta.file_type(),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if kind.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}
