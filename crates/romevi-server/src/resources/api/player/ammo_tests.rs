// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The ammunition methods and hooks of `Player`, as scripts use them.
use romevi_session::PlayerId;
use serde_json::json;

use super::asked;
use crate::resources::api::player::tests::{Fixture, player, run, seen, turn};
use crate::world::ammo::Gain;

#[test]
fn a_handler_s_true_lets_the_player_keep_rounds_and_silence_does_not() {
    let fixture = Fixture::new(
        r#"
        Player.OnAmmoChanging(function(player, change)
            seen(player.Id, change.ammo, change.old, change.new, change.cause)
            if change.new - change.old <= 10 then return true end
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    let gain = |rounds| Gain {
        player: PlayerId::new(1),
        ammo: 9,
        rounds,
        old: 5,
    };
    assert!(asked(&mut host.runtime, gain(10)));
    assert!(!asked(&mut host.runtime, gain(11)));
    turn(&mut host);
    let heard = seen(&mut host);
    let first = [json!(1), json!(9), json!(5), json!(15), json!("gain")];
    assert_eq!(heard[0], first);
}

#[test]
fn rounds_outside_what_a_player_has_are_a_mistake() {
    let fixture = Fixture::new(
        r#"
        Command.Register('try', function()
            local one = Player.Get(1)
            local pistol = 'WEAPONSPEC_PISTOL_SERVICE_DEFAULT'
            for _, rounds in ipairs({ -1, 10000 }) do
                local ok, why = pcall(one.GiveAmmo, one, pistol, rounds)
                seen(ok, why:find('must be 0 to 9999 rounds', 1, true) ~= nil)
            end
            seen(one:GetAmmo(pistol), next(one:GetAllAmmo()) == nil)
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "try");
    let mistake = [json!(false), json!(true)];
    let heard = seen(&mut host);
    assert_eq!(heard[0], mistake);
    assert_eq!(heard[1], mistake);
    assert_eq!(heard[2], [json!(0), json!(true)]);
}
