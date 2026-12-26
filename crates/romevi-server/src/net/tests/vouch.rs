// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Connections counted by their player's profile: a seat joined with a sign-in ticket counts
//! its connection toward the profile, a guest's stays counted by its address.
use super::*;
use crate::net::vouched::PROFILE_CONNECTIONS;

/// A server without a key that signs players in, and a ticket for one profile.
fn signing_server() -> (Server, u64, String) {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 8,
        key: String::new(),
    })
    .unwrap();
    server.set_accounts(
        auth::Auth::new(accounts::Store::in_memory(), auth::portal::testing::keys())
            .expect("accounts"),
    );
    let store = server.shared.accounts.get().expect("accounts on").store();
    let profile = store.sign_in("account-river", "River", 0).expect("profile");
    let key = crate::identity::ticket::Key::stored_in(store).expect("key");
    let ticket = key.issue(profile.id, u64::MAX / 2);
    (server, profile.id, ticket)
}

/// Sends `frame` as the first line of a control stream on `link`; the server's answer, and
/// the stream kept open.
fn control(
    server: &Server,
    link: &Arc<Link>,
    frame: &str,
) -> (
    String,
    Wire<romevi_link::memory::Pipe>,
    thread::JoinHandle<Result<(), Error>>,
) {
    let (ours, theirs) = romevi_link::memory::pipe();
    let (shared, serving) = (Arc::clone(&server.shared), Arc::clone(link));
    let side = thread::spawn(move || shared.serve_wire(Wire::over(theirs)?, &serving));
    let mut wire = Wire::over(ours).unwrap();
    wire.write(frame).unwrap();
    (wire.read().unwrap(), wire, side)
}

#[test]
fn a_seat_joined_with_a_ticket_counts_toward_its_profile() {
    let (server, profile, ticket) = signing_server();
    let link = Arc::new(Link::new(None));
    let (answer, _wire, _side) = control(
        &server,
        &link,
        &format!("JOIN {VERSION} guest river - {ticket}"),
    );
    assert!(answer.starts_with("JOINED "), "{answer}");
    assert!(link.vouched());
    assert_eq!(server.shared.vouched.held(profile), 1);
}

#[test]
fn a_guest_seat_stays_counted_by_its_address() {
    let (server, _, _) = signing_server();
    let link = Arc::new(Link::new(None));
    let (answer, _wire, _side) = control(&server, &link, &format!("JOIN {VERSION} guest plain -"));
    assert!(answer.starts_with("JOINED "), "{answer}");
    assert!(!link.vouched());
}

#[test]
fn a_profile_past_its_connections_stays_counted_by_address() {
    let (server, profile, _) = signing_server();
    let links: Vec<Arc<Link>> = (0..=PROFILE_CONNECTIONS)
        .map(|_| Arc::new(Link::new(None)))
        .collect();
    for link in &links {
        link.vouch_for(&server.shared.vouched, profile);
    }
    let vouched = links.iter().filter(|link| link.vouched()).count();
    assert_eq!(vouched, PROFILE_CONNECTIONS);
    assert!(!links[PROFILE_CONNECTIONS].vouched());
    drop(links);
    assert_eq!(server.shared.vouched.held(profile), 0);
}
