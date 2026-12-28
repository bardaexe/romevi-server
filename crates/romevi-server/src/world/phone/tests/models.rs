// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The phone each player takes out: kept by the server, told to every game.

use romevi_session::order::PhoneModels;
use romevi_session::phone::MODELS;

use super::*;

const OTHER: u64 = 8;

/// Every `phoneModels` entry each player's game was sent, in order.
fn models_sent(registry: &mut Registry) -> Vec<(u64, (u64, u64))> {
    registry.flush(&Defaults::default());
    registry
        .take_out()
        .into_iter()
        .filter_map(|(to, order)| match order {
            Order::PhoneModels(PhoneModels { players }) => Some((to, players)),
            _ => None,
        })
        .flat_map(|(to, players)| players.into_iter().map(move |entry| (to, entry)))
        .collect()
}

fn two_players() -> Registry {
    let mut registry = registry();
    registry.joined(OTHER, "Other");
    registry.support(OTHER, Support::ALL);
    models_sent(&mut registry);
    registry
}

#[test]
fn a_model_is_kept_and_told_to_every_game() {
    let mut registry = two_players();
    assert_eq!(registry.model(PLAYER), None);
    registry.set_model(PLAYER, "shop", Some(MODELS[2])).unwrap();
    assert_eq!(registry.model(PLAYER), Some(MODELS[2]));
    let sent = models_sent(&mut registry);
    assert_eq!(
        sent,
        vec![(PLAYER, (PLAYER, MODELS[2])), (OTHER, (PLAYER, MODELS[2]))]
    );
    // The same model again tells nobody.
    registry.set_model(PLAYER, "shop", Some(MODELS[2])).unwrap();
    assert!(models_sent(&mut registry).is_empty());
    registry.set_model(PLAYER, "shop", None).unwrap();
    assert_eq!(registry.model(PLAYER), None);
    assert_eq!(
        models_sent(&mut registry),
        vec![(PLAYER, (PLAYER, 0)), (OTHER, (PLAYER, 0))]
    );
}

#[test]
fn only_the_game_s_phones_are_taken() {
    let mut registry = two_players();
    assert_eq!(
        registry.set_model(PLAYER, "shop", Some(0x1234)),
        Err(INVALID)
    );
    assert_eq!(registry.set_model(PLAYER, "shop", Some(0)), Err(INVALID));
    assert_eq!(registry.set_model(99, "shop", Some(MODELS[0])), Err(GONE));
    assert_eq!(registry.model(PLAYER), None);
    assert!(models_sent(&mut registry).is_empty());
}

#[test]
fn a_game_that_says_what_its_phone_can_do_hears_every_model() {
    let mut registry = registry();
    registry.set_model(PLAYER, "shop", Some(MODELS[1])).unwrap();
    // A game that has not said what its phone can do is told nothing yet.
    registry.joined(OTHER, "Other");
    let sent = models_sent(&mut registry);
    assert_eq!(sent, vec![(PLAYER, (PLAYER, MODELS[1]))]);
    registry.support(OTHER, Support::ALL);
    assert_eq!(
        models_sent(&mut registry),
        vec![(OTHER, (PLAYER, MODELS[1]))]
    );
    // A reconnected game hears them all again.
    registry.reconnected(OTHER);
    registry.support(OTHER, Support::ALL);
    assert_eq!(
        models_sent(&mut registry),
        vec![(OTHER, (PLAYER, MODELS[1]))]
    );
}

#[test]
fn a_model_goes_with_its_resource_and_its_player() {
    let mut registry = two_players();
    registry.set_model(PLAYER, "shop", Some(MODELS[4])).unwrap();
    registry.set_model(OTHER, "other", Some(MODELS[0])).unwrap();
    models_sent(&mut registry);
    registry.stopped("shop");
    assert_eq!(registry.model(PLAYER), None);
    assert_eq!(registry.model(OTHER), Some(MODELS[0]));
    assert_eq!(
        models_sent(&mut registry),
        vec![(PLAYER, (PLAYER, 0)), (OTHER, (PLAYER, 0))]
    );
    registry.left(OTHER);
    assert_eq!(models_sent(&mut registry), vec![(PLAYER, (OTHER, 0))]);
}
