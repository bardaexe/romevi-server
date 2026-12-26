// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;

/// A changed game sends whatever name it likes with a good sign-in: everybody sees the one the portal
/// gave, or nobody comes in.
#[test]
fn the_name_a_game_sends_beside_a_sign_in_counts_for_nothing() {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .set_accounts(auth::portal::testing::auth(accounts::Store::in_memory()).expect("accounts"));
    let store = server.shared.accounts.get().expect("accounts on").store();
    let key = crate::identity::ticket::Key::stored_in(store).expect("key");
    let profile = store.sign_in("one", "Autumn Leaf", 0).expect("profile");
    let ticket = key.issue(profile.id, u64::MAX / 2);
    let (joined, _) = server
        .shared
        .join(&format!("JOIN {VERSION} guest Somebody_else - {ticket}"))
        .expect("signed in");
    let lobby = server.shared.lobby.lock().unwrap();
    assert_eq!(lobby.players[&joined.id].name, "Autumn_Leaf");
}
