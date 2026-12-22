// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `reach` and `relays`: how players reach the server now, and the owner's relays.
use super::super::paint::say;
use crate::{
    app::{
        Hub,
        owner_relay::{Relay, State},
    },
    config::{Command, Runs, Table, When},
};

/// Where `help` lists these.
const GROUP: &str = "Server";

/// The commands of this group.
pub(super) const TABLE: Table = Table {
    defined_in: file!(),
    commands: &[
        Command {
            name: "reach",
            aliases: &[],
            group: GROUP,
            help: "How players reach the server: the home network, UPnP, and the address outside (punchable or not) or the relay in front",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
        Command {
            name: "relays",
            aliases: &[],
            group: GROUP,
            help: "The relays in front of the server (sv_relay): each one's link, where players connect, the round trip, its players and what it refused",
            params: &[],
            when: When::Console,
            runs: Runs::Here,
        },
    ],
};

/// `reach`: how players reach the server now.
pub(super) fn reach(shared: &Hub) {
    say(&format!("  reach       {}", shared.reach_line()));
}

/// `relays`: each relay in server.cfg's order, and what the tunnels dropped.
pub(super) fn relays(shared: &Hub) {
    let relays = shared.owner_relays.all();
    if relays.is_empty() {
        say("  no relays: sv_relay is not set");
        return;
    }
    for relay in &relays {
        say(&relay_line(relay));
    }
    let counts = shared.endpoint.tunnel_counts();
    say(&format!(
        "  dropped     {} frames refused · {} direct packets from relayed players · {} strangers · {} unsent",
        counts.frames_refused, counts.routed_dropped, counts.strangers_dropped, counts.unsent
    ));
}

/// One relay's line.
fn relay_line(relay: &Relay) -> String {
    let state = match &relay.state {
        State::Dialling => "dialling".to_owned(),
        State::Linked if relay.answering => "linked".to_owned(),
        State::Linked => "linked, pings unanswered".to_owned(),
        State::Down(why) => format!("down: {why}"),
    };
    let players = relay
        .players
        .map_or_else(|| "-".to_owned(), |players| players.to_string());
    let round_trip = relay
        .round_trip
        .map_or_else(|| "-".to_owned(), |rtt| format!("{} ms", rtt.as_millis()));
    let stats = relay.stats;
    format!(
        "  {:<22} {state} · players at {players} · {round_trip} · {} flows ({} in) · refused {} new, {} over rate",
        relay.named, stats.flows, stats.verified, stats.refused_new, stats.refused_rate
    )
}
