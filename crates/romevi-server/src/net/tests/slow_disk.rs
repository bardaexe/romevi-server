// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A server whose disk stands still: its players are answered as always, and what changed
//! meanwhile is saved once the disk works again.
use super::*;
use crate::store::bans::Reason;
use crate::store::profile_file::TestDisk;
use crate::store::world_file::TestWorld;
use crate::world::money::{Balances, Cause, Change, Purse};

/// Far less than the disk stands still, and enough for a busy PC.
const AT_ONCE: Duration = Duration::from_secs(5);
/// How long the disk stands still: past the 10 s a launcher waits for an answer.
const STALL: Duration = Duration::from_secs(12);

#[test]
fn a_disk_that_stands_still_holds_up_no_player_and_loses_nothing() {
    let (world, disk) = (TestWorld::new("slow-disk"), TestDisk::default());
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_world(&world.0, None).unwrap();
    let profiles = accounts::Store::on_disk(&disk);
    server
        .set_accounts(auth::Auth::new(profiles, auth::portal::testing::keys()).expect("accounts"));
    server.serve_in_background();
    let address = server.local_addr().unwrap();
    let shared = &server.shared;
    let store = shared.accounts.get().unwrap().store();
    let key = crate::identity::ticket::Key::stored_in(store).expect("key");
    store.flush();
    shared.world_file.get().unwrap().flush();

    let (other_program, stall) = (world.stalled(), disk.stall());
    let began = Instant::now();
    let mut games = Vec::new();
    for account in ["account-1", "account-2"] {
        let profile = store.sign_in(account, account, 0).expect("profile");
        let ticket = key.issue(profile.id, u64::MAX / 2);
        let mut game =
            romevi_link::Connection::join_as(address, account, "", Some(&ticket)).expect("joined");
        let listener = game.listen().expect("push stream");
        game.report_loaded(0).expect("free roam");
        games.push((game, listener, profile.id));
    }
    let start = Balances { cash: 10, bank: 0 };
    let earned = shared
        .change_money(
            "account-1",
            Some(start),
            Change::Add(Purse::Cash, 5),
            Cause::Script,
        )
        .unwrap();
    shared
        .player_data()
        .save("account-1", "job", "\"police\"", 1)
        .unwrap();
    let reason = Reason::parse("spam").unwrap();
    store.ban_account(games[1].2, 0, &reason, 1, None).unwrap();
    assert!(shared.authorize_profile(Some(games[1].2)).is_err());
    assert!(began.elapsed() < AT_ONCE, "{:?}", began.elapsed());

    // Past the time a launcher gives the server, the players are still answered.
    std::thread::sleep(STALL.saturating_sub(began.elapsed()));
    let asked = Instant::now();
    games[0].0.report_loaded(0).expect("still answered");
    assert!(asked.elapsed() < AT_ONCE, "{:?}", asked.elapsed());
    let crashed = accounts::Store::on_disk(&disk.as_after_a_crash());
    assert!(crashed.profiles().unwrap().is_empty());

    drop((other_program, stall));
    shared.finish_saves();
    let kept = accounts::Store::on_disk(&disk.as_after_a_crash());
    assert!(kept.is_banned(games[1].2, 2).unwrap());
    let file = world.open();
    let money = crate::app::money::Store::open(&file).unwrap();
    assert_eq!(money.balances("account-1").unwrap(), Some(earned.1));
    let data = crate::store::player_data::Store::open(&file).unwrap();
    assert_eq!(data.load("account-1").unwrap().len(), 1);
}
