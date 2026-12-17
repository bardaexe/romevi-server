// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Commands about reaching the server: invite codes for friends whose way in is not forwarded,
//! and how the server is reached now.
use super::super::paint::{DIM, done, fail, paint, say};
use crate::{
    app::{Hub, reach::MAX_INVITE_HOURS},
    config::{Command, Param, Runs, Table, When},
};
use romevi_script::ParamKind;
use std::sync::Arc;

/// Where `help` lists these.
const GROUP: &str = "Server";
/// How long an invite code lasts when `invite` names no time, in hours.
const DEFAULT_INVITE_HOURS: u32 = 24;

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "invite",
            aliases: &[],
            group: GROUP,
            help: "A new invite code: friends type it in the launcher to join, even when no port is forwarded",
            params: &[Param::new(
                "hours",
                ParamKind::Integer,
                true,
                "How long the code works: 1 to 168 hours (24 when left out)",
            )],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "uninvite",
            aliases: &[],
            group: GROUP,
            help: "End every invite code of this server at once",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "reach",
            aliases: &[],
            group: GROUP,
            help: "How players reach the server: sv_reach, the home network, UPnP, the address outside",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
    ],
};

/// The hours `invite` was given: 1 to [`MAX_INVITE_HOURS`], [`DEFAULT_INVITE_HOURS`] when none.
fn hours(given: Option<&str>) -> Result<u32, String> {
    let Some(given) = given else {
        return Ok(DEFAULT_INVITE_HOURS);
    };
    match given.trim().parse::<u32>() {
        Ok(hours) if (1..=MAX_INVITE_HOURS).contains(&hours) => Ok(hours),
        _ => Err(format!("an invite lasts 1 to {MAX_INVITE_HOURS} hours")),
    }
}

/// `invite [hours]`: asks the portal on a worker of its own, so the console stays free, and
/// prints the code when it comes.
pub(super) fn invite(shared: &Arc<Hub>, given: Option<&str>) {
    let hours = match hours(given) {
        Ok(hours) => hours,
        Err(why) => return fail(&why),
    };
    let hub = Arc::clone(shared);
    let asked = std::thread::Builder::new()
        .name("romevi-invite".into())
        .spawn(move || match hub.invite(hours) {
            Ok(invite) => {
                done(&format!(
                    "invite code {} · works until {} (UTC)",
                    invite.code, invite.expires_at
                ));
                say(&paint(
                    DIM,
                    "Friends type it in the launcher (Servers › Join with a code). uninvite ends every code.",
                ));
            }
            Err(why) => fail(&format!("no invite code: {why}")),
        });
    if asked.is_err() {
        fail("no invite code: the request could not start");
    }
}

/// `uninvite`: ends every code, on a worker of its own.
pub(super) fn uninvite(shared: &Arc<Hub>) {
    let hub = Arc::clone(shared);
    let asked = std::thread::Builder::new()
        .name("romevi-invite".into())
        .spawn(move || match hub.uninvite() {
            Ok(count) => done(&format!("{count} invite codes ended")),
            Err(why) => fail(&format!("the codes could not be ended: {why}")),
        });
    if asked.is_err() {
        fail("the codes could not be ended: the request could not start");
    }
}

/// `reach`: how players reach the server now.
pub(super) fn reach(shared: &Hub) {
    say(&format!("  reach       {}", shared.reach_line()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invite_lasts_a_day_unless_told_and_never_past_a_week() {
        assert_eq!(hours(None), Ok(DEFAULT_INVITE_HOURS));
        assert_eq!(hours(Some("2")), Ok(2));
        assert_eq!(hours(Some("168")), Ok(MAX_INVITE_HOURS));
        for wrong in ["0", "169", "-1", "soon"] {
            assert!(hours(Some(wrong)).is_err(), "{wrong}");
        }
    }
}
