// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The orders about players: who plays, who was here, the notes on them and what was done, and
//! warning, removing and banning them.
use std::collections::BTreeSet;
use std::time::Instant;

use romevi_session::PlayerId;
use serde_json::{Value, json};

use crate::app::Hub;
use crate::app::hub::wall_clock;
use crate::identity::moderation::{Action, Command, DEFAULT_REASON, LONGEST_BAN, Removal};
use crate::panel::order::{Order, Outcome, Refusal};
use crate::store::accounts::Profile;
use crate::store::bans::Reason;

/// How many players who were here one page lists.
const PAGE: usize = 50;
/// The longest note, in characters.
const MAX_NOTE: usize = 1000;

pub(super) fn answer(hub: &Hub, order: &Order) -> Outcome {
    match order.kind.as_str() {
        "players.list" => Ok(json!({ "players": playing(hub) })),
        "players.known" => known(hub, order),
        "players.one" => one(hub, order),
        "players.warn" => warn(hub, order),
        "players.kick" => remove(hub, order, Removal::Kick),
        "players.ban" => ban(hub, order),
        "players.unban" => unban(hub, order),
        "players.note" => note(hub, order),
        "players.forget_note" => forget_note(hub, order),
        _ => Err(Refusal::unavailable("this server does not know that order")),
    }
}

/// Everyone who holds a seat. A profile's number is text: a browser's numbers are too short.
fn playing(hub: &Hub) -> Vec<Value> {
    let now = Instant::now();
    hub.world(|lobby| {
        let seats = lobby.seats.iter();
        seats
            .map(|(id, seat)| {
                json!({
                    "id": id.get(),
                    "name": lobby.name(*id),
                    "profile": seat.profile.map(|profile| profile.to_string()),
                    "account": seat.account,
                    "admin": hub.is_admin(*id, seat),
                    "seconds": now.saturating_duration_since(seat.joined).as_secs(),
                    "reconnecting": seat.connection == 0,
                    "loading": seat.loading(now).is_some(),
                })
            })
            .collect()
    })
}

/// The players this server knows, the last seen first: a page of those whose name or number holds
/// the text.
fn known(hub: &Hub, order: &Order) -> Outcome {
    let store = accounts(hub)?;
    let text = order.args["text"].as_str().unwrap_or_default().trim();
    let text = text.to_lowercase();
    let skip = usize::try_from(order.args["skip"].as_u64().unwrap_or(0)).unwrap_or(usize::MAX);
    let here = present(hub);
    let mut profiles = store.profiles()?;
    profiles.retain(|profile| {
        text.is_empty()
            || profile.name.to_lowercase().contains(&text)
            || profile.id.to_string() == text
            || profile.account == text
    });
    profiles.sort_by_key(|profile| std::cmp::Reverse(profile.last_seen));
    let total = profiles.len();
    let page: anyhow::Result<Vec<Value>> = profiles
        .iter()
        .skip(skip)
        .take(PAGE)
        .map(|profile| {
            let mut shown = shown(profile);
            shown["playing"] = here.contains(&profile.id).into();
            shown["banned"] = store.is_banned(profile.id, wall_clock())?.into();
            Ok(shown)
        })
        .collect();
    Ok(json!({ "players": page?, "total": total }))
}

fn shown(profile: &Profile) -> Value {
    json!({
        "profile": profile.id.to_string(),
        "name": profile.name,
        "account": profile.account,
        "first_seen": profile.first_seen,
        "last_seen": profile.last_seen,
    })
}

/// The profiles playing now.
fn present(hub: &Hub) -> BTreeSet<u64> {
    hub.world(|lobby| {
        lobby
            .seats
            .values()
            .filter_map(|seat| seat.profile)
            .collect()
    })
}

fn one(hub: &Hub, order: &Order) -> Outcome {
    let profile = profile(order)?;
    let store = accounts(hub)?;
    let known = store
        .profile(profile)?
        .ok_or_else(|| Refusal::missing("this server does not know that player"))?;
    let staff = hub.staff.get();
    let read = |error: rusqlite::Error| Refusal::failed(error.to_string());
    let mut told = shown(&known);
    told["playing"] = present(hub).contains(&profile).into();
    told["ban"] = json!(store.ban_of(profile, wall_clock())?);
    told["notes"] = match staff {
        Some(staff) => json!(staff.notes(profile).map_err(read)?),
        None => json!([]),
    };
    told["actions"] = match staff {
        Some(staff) => json!(staff.done(profile).map_err(read)?),
        None => json!([]),
    };
    Ok(told)
}

/// The words of a warning, in the player's own game.
fn warn(hub: &Hub, order: &Order) -> Outcome {
    let reason = reason(order)?;
    let player = order.number("player")?;
    let profile = seat(hub, player)?.1;
    if !hub.tell(Some(player), "A warning from the server", reason.text()) {
        return Err(Refusal::failed(
            "the resources are busy; try again in a moment",
        ));
    }
    info!(
        "admin",
        "player {player} warned by {} · {}",
        order.by.name,
        reason.text()
    );
    if let Some(profile) = profile {
        hub.record_action(profile, &order.by.name, "warn", reason.text());
    }
    Ok(json!({}))
}

fn remove(hub: &Hub, order: &Order, removal: Removal) -> Outcome {
    let player = order.number("player")?;
    let command = Command {
        source: 0,
        connection: 0,
        action: Action::Remove {
            target: player,
            connection: seat(hub, player)?.0,
            removal,
            reason: reason(order)?,
            length: length(order)?,
        },
    };
    let said = hub.moderate_as(command, Some(&order.by.name))?;
    Ok(json!({ "said": said }))
}

/// A ban: of a player who plays now by their number, or of anyone the server knows by profile.
fn ban(hub: &Hub, order: &Order) -> Outcome {
    if order.args["player"].is_u64() {
        return remove(hub, order, Removal::Ban);
    }
    let (profile, reason, length) = (profile(order)?, reason(order)?, length(order)?);
    // Playing already: their game is closed too.
    let seated = hub.world(|lobby| {
        let seat = |(id, seat): (&PlayerId, &crate::app::Seat)| {
            (seat.profile == Some(profile) && seat.connection != 0)
                .then_some((id.get(), seat.connection))
        };
        lobby.seats.iter().find_map(seat)
    });
    if let Some((target, connection)) = seated {
        let command = Command {
            source: 0,
            connection: 0,
            action: Action::Remove {
                target,
                connection,
                removal: Removal::Ban,
                reason,
                length,
            },
        };
        let said = hub.moderate_as(command, Some(&order.by.name))?;
        return Ok(json!({ "said": said }));
    }
    let now = wall_clock();
    let until = length.map(|seconds| now.saturating_add(seconds));
    accounts(hub)?.ban_account(profile, 0, &reason, now, until)?;
    hub.launchers.revoke_profile(profile);
    info!(
        "admin",
        "account {profile} banned by {} · {}",
        order.by.name,
        reason.text()
    );
    hub.record_action(profile, &order.by.name, "ban", reason.text());
    Ok(json!({}))
}

fn unban(hub: &Hub, order: &Order) -> Outcome {
    let account = profile(order)?;
    let command = Command {
        source: 0,
        connection: 0,
        action: Action::Unban { account },
    };
    let said = hub.moderate_as(command, Some(&order.by.name))?;
    Ok(json!({ "said": said }))
}

fn note(hub: &Hub, order: &Order) -> Outcome {
    let (profile, text) = (profile(order)?, order.text("text")?.trim());
    if text.is_empty() || text.chars().count() > MAX_NOTE {
        return Err(Refusal::bad(format!(
            "a note is 1 to {MAX_NOTE} characters"
        )));
    }
    if accounts(hub)?.profile(profile)?.is_none() {
        return Err(Refusal::missing("this server does not know that player"));
    }
    let now = i64::try_from(wall_clock()).unwrap_or(i64::MAX);
    staff(hub)?
        .note(profile, &order.by.name, text, now)
        .map_err(|error| Refusal::failed(error.to_string()))?;
    Ok(json!({}))
}

fn forget_note(hub: &Hub, order: &Order) -> Outcome {
    let id = i64::try_from(order.number("note")?).unwrap_or(i64::MAX);
    let gone = staff(hub)?
        .forget(profile(order)?, id)
        .map_err(|error| Refusal::failed(error.to_string()))?;
    match gone {
        true => Ok(json!({})),
        false => Err(Refusal::missing("that note is gone already")),
    }
}

fn accounts(hub: &Hub) -> Result<&crate::store::accounts::Store, Refusal> {
    let accounts = hub.accounts.get();
    let accounts = accounts.ok_or_else(|| Refusal::unavailable("this server has no accounts"))?;
    Ok(accounts.store())
}

fn staff(hub: &Hub) -> Result<&crate::store::staff::Store, Refusal> {
    let staff = hub.staff.get();
    staff.ok_or_else(|| Refusal::unavailable("this server keeps no notes"))
}

/// The connection and the profile of player `id`, when they play now.
fn seat(hub: &Hub, id: u64) -> Result<(u64, Option<u64>), Refusal> {
    hub.world(|lobby| {
        let seat = lobby.seats.get(&PlayerId::new(id))?;
        (seat.left.is_none() && seat.connection != 0).then_some((seat.connection, seat.profile))
    })
    .ok_or_else(|| Refusal::missing("that player is not connected any more"))
}

/// The profile an order names, as text.
fn profile(order: &Order) -> Result<u64, Refusal> {
    let text = order.text("profile")?;
    text.parse().map_err(|_| Refusal::bad("that is no player"))
}

fn reason(order: &Order) -> Result<Reason, Refusal> {
    let text = order.args["reason"].as_str().unwrap_or_default().trim();
    let text = if text.is_empty() {
        DEFAULT_REASON
    } else {
        text
    };
    Reason::parse(text).ok_or_else(|| Refusal::bad("a reason is one line of at most 256 bytes"))
}

/// How long a ban lasts, in seconds; none for ever.
fn length(order: &Order) -> Result<Option<u64>, Refusal> {
    match order.args["seconds"].as_u64() {
        None => Ok(None),
        Some(seconds) if (1..=LONGEST_BAN).contains(&seconds) => Ok(Some(seconds)),
        Some(_) => Err(Refusal::bad("a ban lasts at most ten years, or for ever")),
    }
}
