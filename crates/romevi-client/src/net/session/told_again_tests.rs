// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What this game tells a server only once, or only when it changes, a new session hears again: a
//! server joined by a switch, or one that came back, knows nothing of what the last one was told.
//! A report that stays unsaid leaves the player outside the world for good, as `in free roam` once
//! did after every switch.

use romevi_session::packet::ToServer;

/// What makes a new session hear a report again: its test. `None` for what is said each time it
/// happens. A new packet does not compile here until somebody has decided which it is.
fn told_again(packet: &ToServer) -> Option<&'static str> {
    match packet {
        ToServer::Check { .. } => Some("Session::seated, for a join, a switch and a reconnect"),
        ToServer::Hooks { .. } => Some("combat::blasts::orders"),
        ToServer::Burning { .. } => Some("combat::blasts::orders"),
        ToServer::Aim { .. } => Some("combat::aim"),
        ToServer::AmmoType { .. } | ToServer::AmmoReport { .. } => Some("combat::ammo"),
        ToServer::UiSupport(_) => Some("gameui"),
        ToServer::UiSwitcherSupport { .. } => Some("gameui::switcher"),
        ToServer::PhoneSupport(_)
        | ToServer::PhoneAppsSupport { .. }
        | ToServer::PhoneState { .. } => Some("world::phone"),
        ToServer::AssetsState(_) => Some("assets"),
        ToServer::SkySupport { .. } | ToServer::SkyTold(_) => Some("platform::sky"),
        ToServer::EventReport(_) => Some("world::events, whether this game can host"),
        ToServer::VoiceRecordable { .. } => Some("capture"),
        ToServer::ScreenUsed { .. } => Some("world::model_screens, every few seconds"),
        ToServer::PedSupport(_) => Some("world::peds::fights"),
        ToServer::FittedSupport => Some("world::vehicles::parts_game"),
        ToServer::ConsoleSupport { .. } => Some("pages::console"),
        ToServer::ConsoleSignIn { .. }
        | ToServer::NuiCallback { .. }
        | ToServer::NuiReleased { .. }
        | ToServer::NativeResult { .. }
        | ToServer::Done { .. }
        | ToServer::Failed { .. }
        | ToServer::Report { .. }
        | ToServer::Shot { .. }
        | ToServer::AmmoGained { .. }
        | ToServer::Propose { .. }
        | ToServer::Seat { .. }
        | ToServer::Leave { .. }
        | ToServer::Radio { .. }
        | ToServer::Dirt { .. }
        | ToServer::Fuel { .. }
        | ToServer::FilledUp { .. }
        | ToServer::Repaired { .. }
        | ToServer::Plate { .. }
        | ToServer::Fitted(_)
        | ToServer::Condition { .. }
        | ToServer::Alarm { .. }
        | ToServer::TaskEnded { .. }
        | ToServer::RideSeat { .. }
        | ToServer::Take { .. }
        | ToServer::Street { .. }
        | ToServer::Appearance { .. }
        | ToServer::Lost { .. }
        | ToServer::Explosion(_)
        | ToServer::Projectile(_)
        | ToServer::Fire(_)
        | ToServer::Ended { .. }
        | ToServer::UiUsed { .. }
        | ToServer::UiMenuSelected { .. }
        | ToServer::UiMenuHighlighted { .. }
        | ToServer::UiMenuClosed { .. }
        | ToServer::UiDialogAnswer { .. }
        | ToServer::UiPauseSelected { .. }
        | ToServer::UiPauseChanged { .. }
        | ToServer::UiPauseOpened { .. }
        | ToServer::UiPauseClosed { .. }
        | ToServer::UiSwitcherOpened
        | ToServer::UiSwitcherClosed { .. }
        | ToServer::Spawned(_)
        | ToServer::PhoneEvent(_)
        | ToServer::PhoneAct(_)
        | ToServer::LookMade { .. }
        | ToServer::Sit { .. }
        | ToServer::MoneyMoved { .. }
        | ToServer::PhotoPart(_)
        | ToServer::PhotoFailed(_)
        | ToServer::RecordStarted { .. }
        | ToServer::RecordRefused { .. }
        | ToServer::RecordEnded { .. }
        | ToServer::Model(_)
        | ToServer::MapObject(_)
        | ToServer::GuardNote { .. }
        | ToServer::ScriptEffect { .. } => None,
    }
}

#[test]
fn a_report_said_once_names_what_says_it_again() {
    assert!(told_again(&ToServer::Hooks { on: true }).is_some());
    assert!(told_again(&ToServer::Aim { target: None }).is_some());
    let done = ToServer::Done {
        task: 1,
        results: Vec::new(),
    };
    assert!(told_again(&done).is_none());
}

/// The name of the runtime was told after a join only, not to a server that came back.
#[test]
fn both_ways_onto_a_server_pass_the_seat() {
    for (file, text) in [
        ("thread.rs", include_str!("thread.rs")),
        ("play.rs", include_str!("play.rs")),
    ] {
        assert!(text.contains("self.seated("), "{file}");
        let elsewhere = text.replace("pub(super) fn seated(", "");
        assert_eq!(
            elsewhere.matches("other_runtime::tell(").count(),
            usize::from(file == "thread.rs"),
            "{file}: told in `seated` alone"
        );
    }
}
