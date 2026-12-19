// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The weapon attachments as the server keeps them: who is told, after a spawn, with the weapon
//! taken, a player leaving, a list refused, and the orders' size; and the Lua methods.
use super::attachments::ATTACHMENTS_PER_ORDER;
use super::tests::{Fixture, player, run, seen, turn};
use super::{Book, left, spawned};
use romevi_session::order::{Order, WeaponAttachments};
use romevi_session::weapon_attachments::{MAX_WEAPON_ATTACHMENTS, WeaponAttachmentsProblem};
use serde_json::json;
use std::sync::{Arc, Mutex};

const RIFLE: u32 = 0x5DD5_E66D;
const PISTOL: u32 = 0x1234_5678;

/// One order's entries: (player, weapon, attachments).
type Entries = Vec<(u64, u32, Vec<u32>)>;

/// The attachment orders queued, as (game, its entries).
fn taken(book: &mut Book) -> Vec<(u64, Entries)> {
    std::mem::take(&mut book.orders)
        .into_iter()
        .filter_map(|(game, order)| match order {
            Order::WeaponAttachments(WeaponAttachments { players }) => Some((game, players)),
            _ => None,
        })
        .collect()
}

#[test]
fn attachments_are_told_to_every_game_and_go_with_the_weapon() {
    let mut book = Book::default();
    book.spawned.extend([1, 2]);
    book.set_weapon(1, Some(RIFLE), vec![11, 12]).unwrap();
    let told = vec![(1, RIFLE, vec![11, 12])];
    assert_eq!(taken(&mut book), [(1, told.clone()), (2, told)]);
    assert_eq!(book.attachments(1), [11, 12]);
    // A weapon without attachments, given to one who had none: nobody needs telling.
    book.set_weapon(2, Some(PISTOL), vec![]).unwrap();
    assert!(taken(&mut book).is_empty());
    // A new weapon replaces the list: every game hears the empty one.
    book.set_weapon(1, Some(PISTOL), vec![]).unwrap();
    assert_eq!(taken(&mut book)[0], (1, vec![(1, PISTOL, vec![])]));
    // Taken with the weapon.
    book.set_weapon(1, Some(RIFLE), vec![11]).unwrap();
    taken(&mut book);
    book.set_weapon(1, None, vec![11]).unwrap();
    assert_eq!(taken(&mut book)[0], (1, vec![(1, 0, vec![])]));
    assert!(book.attachments(1).is_empty());
}

#[test]
fn a_list_is_set_on_the_kept_weapon_only_and_checked_first() {
    let mut book = Book::default();
    assert_eq!(book.set_attachments(1, vec![5]), Err(None), "unarmed");
    book.set_weapon(1, Some(RIFLE), vec![5]).unwrap();
    let too_many: Vec<u32> = (1..=MAX_WEAPON_ATTACHMENTS as u32 + 1).collect();
    assert_eq!(
        book.set_attachments(1, too_many),
        Err(Some(WeaponAttachmentsProblem::TooMany(
            MAX_WEAPON_ATTACHMENTS + 1
        )))
    );
    assert_eq!(
        book.set_weapon(1, Some(PISTOL), vec![7, 7]),
        Err(WeaponAttachmentsProblem::Twice(7))
    );
    // Refused lists changed nothing.
    assert_eq!(book.attachments(1), [5]);
    assert_eq!(book.kits[&1].weapon, Some(RIFLE));
    assert_eq!(book.set_attachments(1, vec![6, 7]), Ok(()));
    assert_eq!(book.attachments(1), [6, 7]);
}

#[test]
fn a_spawn_tells_everyone_again_and_a_leaving_player_takes_theirs_off() {
    let players = Arc::new(Mutex::new(Book::default()));
    {
        let mut book = players.lock().unwrap();
        book.spawned.extend([1, 2]);
        book.set_weapon(1, Some(RIFLE), vec![11]).unwrap();
        taken(&mut book);
    }
    // Player 3 enters the world: everyone hears nothing new of 3, and 3 hears player 1's.
    spawned(&players, 3);
    let orders = taken(&mut players.lock().unwrap());
    assert_eq!(orders, [(3, vec![(1, RIFLE, vec![11])])]);
    // Player 1 spawns again: every game in the world hears theirs again.
    spawned(&players, 1);
    let orders = taken(&mut players.lock().unwrap());
    let games: Vec<u64> = orders.iter().map(|(game, _)| *game).collect();
    assert_eq!(games, [1, 2, 3, 1]);
    left(&players, 1);
    let orders = taken(&mut players.lock().unwrap());
    assert!(orders.contains(&(2, vec![(1, RIFLE, vec![])])));
    assert!(players.lock().unwrap().attachments(1).is_empty());
}

#[test]
fn many_players_go_in_orders_that_fit_a_packet() {
    let mut book = Book::default();
    let full: Vec<u32> = (1..=MAX_WEAPON_ATTACHMENTS as u32)
        .map(|attachment| attachment | 0x8000_0000)
        .collect();
    for player in 0..(ATTACHMENTS_PER_ORDER as u64 * 2 + 1) {
        book.set_weapon(player + 1, Some(u32::MAX), full.clone())
            .unwrap();
    }
    book.show_attachments(u64::MAX);
    let orders = taken(&mut book);
    assert_eq!(orders.len(), 3);
    for (_, players) in orders {
        let order = Order::WeaponAttachments(WeaponAttachments { players });
        let bytes = romevi_session::packet::ToClient::Order(order)
            .encode()
            .unwrap();
        assert!(bytes.len() <= romevi_session::packet::MAX_PACKET);
    }
}

#[test]
fn scripts_give_set_and_read_attachments_by_name_or_hash() {
    let fixture = Fixture::new(
        r#"
        Command.Register('fit', function()
            local one = Player.Get(1)
            local ok, why = one:SetWeaponAttachments({ 5 })
            assert(not ok and why == 'unarmed', why)
            assert(one:GiveWeapon('weaponspec_autorifle_assault_default', {
                attachments = { 'weaponmod_x', 0x10 },
            }))
            local got = one:GetWeaponAttachments()
            seen('given', #got, got[1] == Hash.Of('weaponmod_x'), got[2])
            ok, why = pcall(one.SetWeaponAttachments, one, { 3, 3 })
            assert(not ok and why:find('twice'), why)
            ok, why = pcall(one.GiveWeapon, one, 'weaponspec_x', { attachments = { {} } })
            assert(not ok and why:find('a name or a hash'), why)
            assert(one:SetWeaponAttachments({}))
            assert(one:RemoveWeapon())
            seen('emptied', #one:GetWeaponAttachments())
        end)
        "#,
    );
    let mut host = fixture.host(None);
    host.players(vec![player(1)]);
    turn(&mut host);
    run(&mut host, "fit");
    assert_eq!(
        seen(&mut host),
        [
            vec![json!("given"), json!(2), json!(true), json!(0x10)],
            vec![json!("emptied"), json!(0)],
        ]
    );
}
