// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about what the server keeps: its backups and the resources' database.
use super::super::paint::{DIM, GREEN, RED, done, fail, heading, paint, say};
use crate::{
    app::{
        Hub,
        backups::{Backup, Backups, Kind, now, size},
    },
    config::{Command, Param, Runs, Table},
};
use romevi_script::ParamKind;
use std::fmt::Display;

/// Where `help` lists these.
const GROUP: &str = "Data";
/// The width of the name in the list of backups.
const NAME_COLUMN: usize = 36;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "backup",
            aliases: &["backups"],
            group: GROUP,
            help: "What the backups are at, or: make one, list, check or remove them, restore one at the next start",
            params: &[
                Param::choice(
                    "action",
                    &["now", "list", "check", "remove", "restore", "cancel"],
                    true,
                    "What to do; without one, what goes on and when the next is due",
                ),
                Param::new(
                    "backup",
                    ParamKind::Text,
                    true,
                    "A backup's name from the list; for now, a note to find it by",
                ),
            ],
            runs: Runs::Here,
        },
        Command {
            name: "database",
            aliases: &[],
            group: GROUP,
            help: "The resources' database: where it is, its connections, what waits, the last error",
            params: &[],
            runs: Runs::Here,
        },
    ],
};

/// A time in the server's own time zone.
fn clock(seconds: u64) -> String {
    let time = i64::try_from(seconds).ok();
    let time = time.and_then(|time| chrono::DateTime::from_timestamp(time, 0));
    time.map_or_else(String::new, |time| {
        let here = time.with_timezone(&chrono::Local);
        here.format("%Y-%m-%d %H:%M").to_string()
    })
}

/// `backup` and its actions.
pub(super) fn backup(shared: &Hub, args: &[&str]) {
    let Some(backups) = shared.backups() else {
        return fail("this server keeps no files, so it has no backups");
    };
    let what = args.get(1..).unwrap_or_default().join(" ");
    let told = match (args.first().copied(), what.as_str()) {
        (None, _) => return state(backups),
        (Some("list"), _) => return list(backups),
        (Some("now"), note) => backups
            .start(Kind::Manual, note)
            .map(|()| "the backup is being made; the log says when it is done".to_owned()),
        (Some("cancel"), _) => backups.cancel_restore().map(|was| {
            let said = match was {
                true => "the next start restores nothing",
                false => "no backup was waiting to be restored",
            };
            said.to_owned()
        }),
        (Some(_), "") => return fail("which backup? backup list shows their names"),
        (Some("check"), name) => backups
            .check(name)
            .map(|backup| format!("{} is whole: {}", backup.name, about(&backup))),
        (Some("remove"), name) => backups
            .remove(name)
            .map(|()| format!("{name} is removed")),
        (Some("restore"), name) => backups.restore_at_next_start(name).map(|()| {
            format!("{name} is put back at the next start, after a backup of what is there then; backup cancel takes this back")
        }),
        _ => return fail("backup now, list, check, remove, restore or cancel"),
    };
    match told {
        Ok(text) => done(&text),
        Err(why) => fail(&format!("{why:#}")),
    }
}

fn row(name: &str, value: impl Display) {
    say(&format!("  {name:<12}{value}"));
}

fn state(backups: &Backups) {
    let state = backups.state();
    heading("Backups");
    row("folder", backups.folder().display());
    if let Some(running) = &state.running {
        let seconds = now().saturating_sub(running.began);
        let (kind, step) = (running.kind.word(), running.step);
        row("now", format!("{kind} for {seconds} s: {step}"));
    }
    if let Some(last) = &state.last {
        let how = match (&last.name, &last.error) {
            (_, Some(error)) => paint(RED, &format!("failed: {error}")),
            (Some(name), None) => name.clone(),
            (None, None) => String::new(),
        };
        row("last", format!("{} · {how}", clock(last.at)));
    }
    let next = state.next.map(clock);
    row(
        "next",
        next.unwrap_or_else(|| "none by the clock (every_hours = 0)".to_owned()),
    );
    if let Some(name) = &state.restore {
        row("restore", format!("{name}, at the next start"));
    }
}

/// `1.2 MiB, 4 tables with 210 rows (sqlite)` and the note.
fn about(backup: &Backup) -> String {
    let note = match backup.note.is_empty() {
        true => String::new(),
        false => format!(" · {}", backup.note),
    };
    format!(
        "{}, {} tables with {} rows ({}){note}",
        size(backup.bytes),
        backup.tables,
        backup.rows,
        backup.database
    )
}

fn list(backups: &Backups) {
    match backups.list() {
        Ok(list) if list.is_empty() => done("there is no backup yet; backup now makes one"),
        Ok(list) => {
            for backup in list {
                let name = paint(GREEN, &format!("{:<NAME_COLUMN$}", backup.name));
                say(&format!("  {name} {}", paint(DIM, &about(&backup))));
            }
        }
        Err(why) => fail(&format!("{why:#}")),
    }
}

/// `database`.
pub(super) fn database(shared: &Hub) {
    let Some(status) = shared.database().map(|database| database.status()) else {
        return fail("this server has no database");
    };
    heading("The resources' database");
    row("where", &status.place);
    let answers = match status.connected {
        true => paint(GREEN, "connected"),
        false => paint(RED, "not connected"),
    };
    row("state", answers);
    let (open, busy) = (status.connections, status.running);
    row("connections", format!("{open} open · {busy} at work"));
    row("waiting", status.waiting);
    let (count, slowest) = (status.statements, status.slowest_ms);
    row(
        "statements",
        format!("{count} · the slowest took {slowest} ms"),
    );
    if let Some(error) = &status.last_error {
        row("last error", error);
    }
}
