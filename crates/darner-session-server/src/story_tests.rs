use super::*;
use darner_session::{StoryCast, StoryCharacter, StoryCheckpoint, parse_snapshot};

fn bind(mode: Mode, capacity: usize) -> Server {
    bind_with(mode, capacity, MissionTable::default())
}

fn bind_with(mode: Mode, capacity: usize, missions: MissionTable) -> Server {
    Server::bind(ServerOptions {
        listen: ([127, 0, 0, 1], 0).into(),
        mode,
        capacity,
        host_key: String::new(),
        guest_key: String::new(),
        missions,
    })
    .expect("local test server")
}

/// Join and drop the token; most tests only need the member.
fn join<'a>(shared: &'a Shared, frame: &str) -> Result<Member<'a>, Error> {
    shared.join(frame).map(|(member, _)| member)
}

fn sync(epoch: u64, sequence: u32, x: f32) -> String {
    format!("SYNC {epoch} {sequence} {:08x} 00000000 00000000 00000000 00000000 00000000 00000000 0 0 - -", x.to_bits())
}

#[test]
fn a_new_cast_switches_the_guest_to_lucia_and_invalidates_old_motion() {
    // Given: mission 32 needs both protagonists, a guest and a host.
    let table = MissionTable::parse("32 33 duo\n").expect("table");
    let server = bind_with(Mode::Story, 2, table);
    let lobby = &server.shared;
    let join = |role: &str, name: &str| join(lobby, &format!("JOIN {VERSION} {role} {name} -"));
    let snapshot = || parse_snapshot(&lobby.state(None).expect("server snapshot")).expect("wire format");
    let guest = join("guest", "guest").expect("guest joins first");
    let host = join("host", "host").expect("reserved host seat");
    assert!(matches!(join("guest", "extra"), Err(Error::Full)));

    let initial = snapshot();
    let prologue = initial.story.expect("story state");
    assert_eq!(prologue.character(Role::Host), Some(StoryCharacter::Jason));
    assert_eq!(prologue.character(Role::Guest), Some(StoryCharacter::Jason));
    let epoch = initial.world_epoch;
    lobby.request(&guest, &format!("LOADED {epoch}")).expect("guest loaded");
    lobby.request(&guest, &sync(epoch, 1, 1.0)).expect("guest pose");
    assert!(snapshot().players.iter().any(|player| player.motion.is_some()));

    // When: only the host may report progress, and it reaches mission 32.
    assert!(matches!(lobby.request(&guest, "PROGRESS 32 4"), Err(Error::HostOnly)));
    lobby.request(&host, "PROGRESS 32 4").expect("host reaches mission 32");

    // Then: the guest gets Lucia and the old world's motion is gone.
    let after = snapshot();
    let story = after.story.expect("story state");
    assert_eq!(story.character(Role::Host), Some(StoryCharacter::Jason));
    assert_eq!(story.character(Role::Guest), Some(StoryCharacter::Lucia));
    assert_eq!(story.checkpoint, Some(StoryCheckpoint { mission: 32, checkpoint: 4 }));
    assert!(after.world_epoch > epoch);
    lobby.request(&guest, &sync(epoch, 2, 1.0)).expect("stale pose is ignored");
    assert!(snapshot().players.iter().all(|player| player.motion.is_none()));

    // And: a new guest keeps the story; a host leaving ends it.
    lobby.remove_now(guest.id);
    drop(guest);
    let rejoined = join("guest", "new_guest").expect("guest can rejoin");
    assert_eq!(snapshot().story, Some(story));
    assert!(snapshot().players.iter().any(|player| player.id == rejoined.id));
    lobby.remove_now(host.id);
    drop(host);
    assert_eq!(snapshot().story.expect("story state").cast, StoryCast::Prologue);
}

#[test]
fn other_protocol_versions_and_story_frames_are_refused() {
    // Given: a Story lobby with a host.
    let server = bind(Mode::Story, 2);
    let lobby = &server.shared;
    let host = join(lobby, &format!("JOIN {VERSION} host host -")).expect("host");

    // Then: protocol 4 (the client deciding), 5 (the client mapping characters), 6 (no speed or gait), 7 (no rides,
    // combat or hostiles) and unknown versions are refused.
    for frame in ["JOIN 4 guest guest -", "JOIN 5 guest guest -", "JOIN 6 guest guest -", "JOIN 7 guest guest -", "JOIN 8 guest guest -", "JOIN 9 guest guest -", "JOIN 11 guest guest -", "JOIN 3 guest guest -"] {
        assert!(matches!(join(lobby, frame), Err(Error::Version)), "{frame}");
    }
    assert!(matches!(
        lobby.resume("RESUME 4 0123456789abcdef0123456789abcdef"),
        Err(Error::Version)
    ));
    assert!(matches!(lobby.request(&host, "STORY duo 32 4"), Err(Error::BadFrame)));
    assert_eq!(
        parse_snapshot(&lobby.state(None).expect("state")).expect("wire").story,
        Some(StoryState { characters: super::cast_characters(StoryCast::Prologue), ..StoryState::default() })
    );
}

#[test]
fn free_roam_round_trips_without_a_story_cast() {
    let server = bind(Mode::FreeRoam, 4);
    let lobby = &server.shared;
    let host = join(lobby, &format!("JOIN {VERSION} host host -")).expect("host joins");
    assert!(matches!(lobby.request(&host, "OBSERVE 1 jason"), Err(Error::WrongMode)));
    assert!(matches!(lobby.request(&host, "PROGRESS 1 1"), Err(Error::WrongMode)));
    let snapshot = parse_snapshot(&lobby.state(None).expect("server snapshot")).expect("wire format");
    assert!(snapshot.story.is_none());
    assert_eq!(snapshot.capacity, 4);
}

#[test]
fn the_server_decides_the_cast_from_the_host_reports() {
    // Given: a host and a guest in one Story lobby.
    let server = bind(Mode::Story, 2);
    let lobby = &server.shared;
    let snapshot = || parse_snapshot(&lobby.state(None).expect("server snapshot")).expect("wire format");
    let host = join(lobby, &format!("JOIN {VERSION} host host -")).expect("host");
    let guest = join(lobby, &format!("JOIN {VERSION} guest guest -")).expect("guest");
    let epoch = snapshot().world_epoch;

    // When: only the host may report control.
    assert!(matches!(lobby.request(&guest, "OBSERVE 1 lucia"), Err(Error::HostOnly)));
    lobby.request(&host, "OBSERVE 1 lucia").expect("host reports Lucia");
    lobby.request(&host, &sync(epoch, 1, 0.0)).expect("pose before LOADED");
    assert!(snapshot().players.iter().all(|player| player.motion.is_none()));
    lobby.request(&host, &format!("LOADED {epoch}")).expect("host loaded the world");
    lobby.request(&host, &sync(epoch, 2, 0.0)).expect("anchor pose");
    assert_eq!(snapshot().story.expect("story").cast, StoryCast::Prologue);
    lobby
        .lobby
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .cast
        .rewind(cast::CONTROL_SETTLE);
    lobby.request(&host, &sync(epoch, 3, 2.0)).expect("host walks two metres as Lucia");

    // Then: the server assigned Lucia to the host and reset the old world.
    let decided = snapshot();
    let story = decided.story.expect("story");
    assert_eq!(story.cast, StoryCast::LuciaSolo);
    assert_eq!(story.character(Role::Guest), None);
    assert!(decided.world_epoch > epoch);
    assert!(decided.players.iter().all(|player| player.motion.is_none()));

    // And: a new host starts again from the Prologue with nothing demonstrated.
    lobby.remove_now(host.id);
    drop(host);
    let host = join(lobby, &format!("JOIN {VERSION} host host2 -")).expect("new host");
    assert_eq!(snapshot().story.expect("story").cast, StoryCast::Prologue);
    let epoch = snapshot().world_epoch;
    lobby.request(&host, &format!("LOADED {epoch}")).expect("loaded");
    lobby.request(&host, "OBSERVE 1 jason").expect("report");
    lobby.request(&host, &sync(epoch, 1, 0.0)).expect("pose");
    lobby.lobby.lock().unwrap_or_else(|e| e.into_inner()).cast.rewind(cast::CONTROL_SETTLE);
    lobby
        .request(&host, &sync(epoch, 2, 2.0))
        .expect("Jason walks, but Lucia was demonstrated by the previous host");
    assert_eq!(snapshot().story.expect("story").cast, StoryCast::Prologue);
}

#[test]
fn the_server_orders_story_progress_with_its_mission_table() {
    // Given: a table where mission 32 leads to 33 (which forces Duo) only.
    let table = MissionTable::parse("32 33 -\n33 - duo\n").expect("table");
    let server = bind_with(Mode::Story, 2, table);
    let lobby = &server.shared;
    let snapshot = || parse_snapshot(&lobby.state(None).expect("server snapshot")).expect("wire format");
    let host = join(lobby, &format!("JOIN {VERSION} host host -")).expect("host");
    let guest = join(lobby, &format!("JOIN {VERSION} guest guest -")).expect("guest");
    let mark = |mission, checkpoint| Some(StoryCheckpoint { mission, checkpoint });

    // When/Then: only the host reports, and the first report starts a world.
    assert!(matches!(lobby.request(&guest, "PROGRESS 32 0"), Err(Error::HostOnly)));
    let start = snapshot().world_epoch;
    lobby.request(&host, "PROGRESS 32 0").expect("first checkpoint");
    let first = snapshot();
    assert_eq!(first.story.expect("story").checkpoint, mark(32, 0));
    assert!(first.world_epoch > start);

    // A later checkpoint keeps the world; the guest's motion survives it.
    lobby.request(&guest, &format!("LOADED {}", first.world_epoch)).expect("guest loaded");
    lobby.request(&guest, &sync(first.world_epoch, 1, 0.0)).expect("guest pose");
    lobby.request(&host, "PROGRESS 32 3").expect("advance");
    let advanced = snapshot();
    assert_eq!(advanced.story.expect("story").checkpoint, mark(32, 3));
    assert_eq!(advanced.world_epoch, first.world_epoch);
    assert!(advanced.players.iter().any(|player| player.motion.is_some()));

    // An earlier checkpoint is a reload and resets the world.
    lobby.request(&host, "PROGRESS 32 1").expect("reload");
    let reloaded = snapshot();
    assert_eq!(reloaded.story.expect("story").checkpoint, mark(32, 1));
    assert!(reloaded.world_epoch > advanced.world_epoch);

    // A mission the table does not allow is refused and changes nothing.
    assert!(matches!(lobby.request(&host, "PROGRESS 40 0"), Err(Error::Progress)));
    assert_eq!(snapshot().story, reloaded.story);

    // An allowed mission forces its cast, and play cannot change it.
    lobby.request(&host, "PROGRESS 33 0").expect("next mission");
    let duo = snapshot();
    assert_eq!(duo.story.expect("story").cast, StoryCast::Duo);
    let epoch = duo.world_epoch;
    lobby.request(&host, &format!("LOADED {epoch}")).expect("loaded");
    lobby.request(&host, "OBSERVE 1 lucia").expect("report");
    lobby.request(&host, &sync(epoch, 1, 0.0)).expect("pose");
    lobby.lobby.lock().unwrap_or_else(|e| e.into_inner()).cast.rewind(cast::CONTROL_SETTLE);
    lobby.request(&host, &sync(epoch, 2, 5.0)).expect("walk");
    assert_eq!(snapshot().story.expect("story").cast, StoryCast::Duo);
}

#[test]
fn a_seat_survives_a_dropped_connection_for_the_grace_time() {
    // Given: a host in a story that has moved on, and a guest.
    let server = bind(Mode::Story, 2);
    let lobby = &server.shared;
    let snapshot = || parse_snapshot(&lobby.state(None).expect("server snapshot")).expect("wire format");
    let (host, token) = lobby.join(&format!("JOIN {VERSION} host host -")).expect("host");
    let (guest, _) = lobby.join(&format!("JOIN {VERSION} guest guest -")).expect("guest");
    lobby.request(&host, "PROGRESS 32 4").expect("progress");
    let before = snapshot();

    // When: the host's connection drops and it resumes with its token.
    let id = host.id;
    drop(host);
    assert_eq!(snapshot().story, before.story);
    assert!(snapshot().players.iter().any(|player| player.id == id));
    assert!(matches!(lobby.join(&format!("JOIN {VERSION} host other -")), Err(Error::HostPresent)));
    assert!(matches!(lobby.resume(&format!("RESUME {VERSION} 0123456789abcdef0123456789abcdef")), Err(Error::Key)));
    assert!(matches!(lobby.resume(&format!("RESUME {VERSION} not-a-token")), Err(Error::BadFrame)));
    assert!(matches!(lobby.resume(&format!("RESUME 4 {token}")), Err(Error::Version)));
    let (host, renewed) = lobby.resume(&format!("RESUME {VERSION} {token}")).expect("resume");

    // Then: same seat, same story and world, a new token; the old one is spent.
    assert_eq!(host.id, id);
    assert_ne!(renewed, token);
    let after = snapshot();
    assert_eq!(after.story, before.story);
    assert_eq!(after.world_epoch, before.world_epoch);
    assert!(matches!(lobby.resume(&format!("RESUME {VERSION} {token}")), Err(Error::Key)));

    // And: a resume while the old connection is still open takes the seat over.
    let (newest, _) = lobby.resume(&format!("RESUME {VERSION} {renewed}")).expect("take over");
    assert!(!lobby.holds_seat(&host));
    assert!(lobby.holds_seat(&newest));
    drop(host);
    assert!(snapshot().players.iter().any(|player| player.id == id));

    // And: after the grace time the seat is freed and the story ends.
    drop(newest);
    lobby.lobby.lock().unwrap_or_else(|e| e.into_inner()).rewind_departures(GRACE);
    lobby.request(&guest, "POLL").expect("any request expires old seats");
    let expired = snapshot();
    assert!(expired.players.iter().all(|player| player.id != id));
    assert_eq!(expired.story, Some(StoryState { characters: super::cast_characters(StoryCast::Prologue), ..StoryState::default() }));

    // And: the guest's seat is kept the same way, then freed.
    let guest_id = guest.id;
    drop(guest);
    assert!(snapshot().players.iter().any(|player| player.id == guest_id));
    let mut state = lobby.lobby.lock().unwrap_or_else(|e| e.into_inner());
    state.rewind_departures(GRACE);
    state.expire(Instant::now(), Mode::Story);
    drop(state);
    assert!(snapshot().players.iter().all(|player| player.id != guest_id));
}

#[test]
fn members_get_checked_motion_and_only_nearby_players() {
    // Given: free roam with three loaded players.
    let server = bind(Mode::FreeRoam, 4);
    let lobby = &server.shared;
    let near = join(lobby, &format!("JOIN {VERSION} guest near -")).expect("near");
    let far = join(lobby, &format!("JOIN {VERSION} guest far -")).expect("far");
    let other = join(lobby, &format!("JOIN {VERSION} guest other -")).expect("other");
    let epoch = parse_snapshot(&lobby.state(None).expect("state")).expect("wire").world_epoch;
    for member in [&near, &far, &other] {
        lobby.request(member, &format!("LOADED {epoch}")).expect("loaded");
    }
    lobby.request(&near, &sync(epoch, 1, 0.0)).expect("near pose");
    lobby.request(&far, &sync(epoch, 1, 500.0)).expect("far pose");
    lobby.request(&other, &sync(epoch, 1, 50.0)).expect("other pose");

    // When: each asks for the lobby.
    let seen = |member: &Member<'_>| {
        parse_snapshot(&lobby.request(member, "POLL").expect("poll"))
            .expect("wire")
            .players
            .iter()
            .filter(|player| player.motion.is_some())
            .map(|player| player.name.clone())
            .collect::<Vec<_>>()
    };

    // Then: members see themselves and players within the radius;
    // inspection sees everyone.
    assert_eq!(seen(&near), ["near", "other"]);
    assert_eq!(seen(&far), ["far"]);
    assert_eq!(seen(&other), ["near", "other"]);

    // And: an impossible jump is not stored.
    lobby.request(&near, &sync(epoch, 2, 5000.0)).expect("jump");
    let positions: Vec<f32> = parse_snapshot(&lobby.state(None).expect("state"))
        .expect("wire")
        .players
        .iter()
        .map(|player| player.motion.and_then(|m| m.transform).expect("pose").position()[0])
        .collect();
    assert_eq!(positions, [0.0, 500.0, 50.0]);

    // And: a member that has not loaded the current world sees nobody.
    let late = join(lobby, &format!("JOIN {VERSION} host late -")).expect("late");
    assert!(seen(&late).is_empty());
}

/// A hostile token at `x` for `NEARBY`.
fn hostile(id: u32, x: f32) -> String {
    let mut token = String::new();
    darner_session::Hostile { id, model: 0xc0, transform: darner_session::Transform::new([x, 0.0, 0.0], 0.0).expect("pose") }
        .write(&mut token)
        .expect("ascii");
    token
}

#[test]
fn hostiles_go_only_to_other_members_near_them_while_fresh() {
    // Given: three free-roam members; a and b stand together, c far away.
    let server = bind(Mode::FreeRoam, 4);
    let lobby = &server.shared;
    let a = join(lobby, &format!("JOIN {VERSION} host a -")).expect("a");
    let b = join(lobby, &format!("JOIN {VERSION} guest b -")).expect("b");
    let c = join(lobby, &format!("JOIN {VERSION} guest c -")).expect("c");
    let epoch = parse_snapshot(&lobby.state(None).expect("state")).expect("wire").world_epoch;
    for (member, x) in [(&a, 0.0), (&b, 10.0), (&c, 1000.0)] {
        lobby.request(member, &format!("LOADED {epoch}")).expect("loaded");
        lobby.request(member, &sync(epoch, 1, x)).expect("pose");
    }
    let seen_by = |member: &Member<'_>| parse_snapshot(&lobby.request(member, "POLL").expect("state")).expect("wire").hostiles;

    // When: a reports a cop beside it and one far beyond its reach.
    let report = format!("NEARBY {epoch} 2 {} {}", hostile(5, 20.0), hostile(6, 900.0));
    assert_eq!(lobby.request(&a, &report).expect("report"), "OK");

    // Then: b sees the near cop as a's; a does not see its own; c is too far.
    let near = seen_by(&b);
    assert_eq!(near.len(), 1);
    assert_eq!((near[0].owner, near[0].hostile.id), (a.id, 5));
    assert!(seen_by(&a).is_empty());
    assert!(seen_by(&c).is_empty());

    // And: a report for another world, too many hostiles, or a stale one is not forwarded.
    assert!(matches!(lobby.request(&a, &format!("NEARBY {epoch} 9")), Err(Error::BadFrame)));
    lobby.request(&a, &format!("NEARBY {} 1 {}", epoch + 1, hostile(7, 20.0))).expect("old world, ignored");
    assert_eq!(seen_by(&b)[0].hostile.id, 5);
    lobby
        .lobby
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .seats
        .get_mut(&a.id)
        .expect("seat")
        .nearby_at = Instant::now().checked_sub(validate::NEARBY_FRESH + Duration::from_millis(1));
    assert!(seen_by(&b).is_empty());

    // An empty report clears what a reported.
    lobby.request(&a, &report).expect("again");
    lobby.request(&a, &format!("NEARBY {epoch} 0")).expect("none now");
    assert!(seen_by(&b).is_empty());
}

fn sync_fighting(epoch: u64, sequence: u32, x: f32, health: u16, wanted: u8) -> String {
    let pose = darner_session::Transform::new([x, 0.0, 0.0], 0.0)
        .expect("pose")
        .with_combat(Some(darner_session::Combat { wanted, weapon: 0, health, aim: None }))
        .expect("combat");
    let mut frame = format!("SYNC {epoch}");
    Motion { sequence, transform: Some(pose) }.write(' ', &mut frame).expect("ascii");
    frame
}

#[test]
fn the_server_keeps_health_and_wanted_levels_and_judges_hits_between_worlds() {
    // Given: a and b stand together, unhurt and not wanted.
    let server = bind(Mode::FreeRoam, 4);
    let lobby = &server.shared;
    let a = join(lobby, &format!("JOIN {VERSION} host a -")).expect("a");
    let b = join(lobby, &format!("JOIN {VERSION} guest b -")).expect("b");
    let epoch = parse_snapshot(&lobby.state(None).expect("state")).expect("wire").world_epoch;
    for (member, x) in [(&a, 0.0), (&b, 10.0)] {
        lobby.request(member, &format!("LOADED {epoch}")).expect("loaded");
        lobby.request(member, &sync_fighting(epoch, 1, x, 200, 0)).expect("pose");
    }
    let state = |member: &Member<'_>| parse_snapshot(&lobby.request(member, "POLL").expect("state")).expect("wire");
    let combat = |member: &Member<'_>, of: PlayerId| {
        state(member)
            .players
            .iter()
            .find(|player| player.id == of)
            .and_then(|player| player.motion?.transform?.combat())
            .expect("combat")
    };

    // Roleplay player damage is applied in full, unlike Story friendly fire.
    lobby.request(&b, &format!("HITS {epoch} 1 p{}:40", a.id)).expect("hit");
    // Then: a's health is the server's, whatever a's game claims.
    assert_eq!(combat(&a, a.id).health, 160);
    lobby.request(&a, &sync_fighting(epoch, 2, 0.0, 200, 3)).expect("a claims full health and gets wanted");
    assert!(combat(&a, a.id).health < 200);

    // Then: a is wanted more, so a's game runs the police around b too.
    assert_eq!(state(&b).police_by, Some(a.id));
    assert_eq!(state(&a).police_by, None);

    // When: b shoots one of a's police.
    lobby.request(&a, &format!("NEARBY {epoch} 1 {}", hostile(5, 20.0))).expect("a's cop");
    lobby.request(&b, &format!("HITS {epoch} 2 h{}:5:80 h{}:6:80", a.id, a.id)).expect("hits on a's cop");
    // Then: a's game is told once to hurt that cop (the unknown one is dropped), and b is wanted.
    let ordered = state(&a).wounds;
    assert_eq!(ordered, vec![Wound { id: 5, amount: 80 }]);
    assert!(state(&a).wounds.is_empty());
    assert_eq!(combat(&b, b.id).wanted, 1);

    // When: a's police hit b's stand-in; b's own game may not report that about a.
    lobby.request(&a, &format!("HITS {epoch} 1 l{}:500", b.id)).expect("police hit b");
    lobby.request(&b, &format!("HITS {epoch} 1 l{}:500", a.id)).expect("ignored");
    // Then: b loses at most 50 for it, a nothing more.
    assert_eq!(combat(&b, b.id).health, 150);

    // When: a's wanted level rises while b, who just fought, stands near.
    lobby.request(&a, &sync_fighting(epoch, 3, 0.0, 200, 4)).expect("a's crime");
    // Then: the crime is b's too.
    assert_eq!(combat(&b, b.id).wanted, 4);

    // When: a loses the police; b's level follows, since a's game ran b's police.
    lobby.request(&a, &sync_fighting(epoch, 4, 0.0, 200, 0)).expect("a escapes");
    assert_eq!(combat(&b, b.id).wanted, 0);

    // And: bad hits are bad frames.
    for bad in [format!("HITS {epoch} 9"), format!("HITS {epoch} 1 p{}:0", a.id), format!("HITS {epoch} 1")] {
        assert!(matches!(lobby.request(&b, &bad), Err(Error::BadFrame)), "{bad}");
    }
}

#[test]
fn a_sign_in_ticket_puts_the_profile_name_on_the_player() {
    fn nobody(_: &str) -> anyhow::Result<auth::DiscordUser> {
        anyhow::bail!("no Discord in tests")
    }
    let server = bind(Mode::FreeRoam, 4);
    // Without player profiles a ticket proves nothing and is not checked.
    assert!(join(&server.shared, &format!("JOIN {VERSION} guest early - t1.1.1.00")).is_ok());
    server.set_accounts(auth::Auth::new(accounts::Store::in_memory(), nobody).expect("accounts"));
    let store = server.shared.accounts.get().expect("accounts on").store();
    let profile = store.sign_in(77, "Autumn Leaf", 0).expect("profile");
    let key = store.ticket_key().expect("key");
    let good = key.issue(profile.id, u64::MAX / 2);

    let member = join(&server.shared, &format!("JOIN {VERSION} host anything - {good}")).expect("signed in");
    let lobby = server.shared.lobby.lock().unwrap();
    assert_eq!(lobby.players[&member.id].name, "Autumn_Leaf");
    assert_eq!(lobby.seats[&member.id].profile, Some(77));
    drop(lobby);

    let expired = key.issue(profile.id, 1);
    for bad in [expired.as_str(), "t1.4d.ffffffff.00", "nonsense"] {
        assert!(matches!(server.shared.join(&format!("JOIN {VERSION} guest g - {bad}")), Err(Error::Ticket)), "{bad}");
    }
    // A plain join still works next to profiles.
    assert!(join(&server.shared, &format!("JOIN {VERSION} guest plain -")).is_ok());
}

#[test]
fn roleplay_player_damage_can_be_lethal_while_coop_friendly_fire_stays_reduced(){
    for (mode,remaining) in [(Mode::Story,190),(Mode::FreeRoam,160)] {
        let server=bind(mode,2);let shared=&server.shared;
        let shooter=join(shared,&format!("JOIN {VERSION} host shooter -")).unwrap();
        let target=join(shared,&format!("JOIN {VERSION} guest target -")).unwrap();
        let epoch=parse_snapshot(&shared.state(None).unwrap()).unwrap().world_epoch;
        for (member,x) in [(&shooter,0.0),(&target,10.0)]{shared.request(member,&format!("LOADED {epoch}")).unwrap();shared.request(member,&sync_fighting(epoch,1,x,200,0)).unwrap();}
        let health=|member:&Member<'_>,id:PlayerId|parse_snapshot(&shared.request(member,"POLL").unwrap()).unwrap().players.into_iter().find(|player|player.id==id).and_then(|player|player.motion?.transform?.combat()).unwrap().health;
        shared.request(&shooter,&format!("HITS {epoch} 1 p{}:40",target.id)).unwrap();assert_eq!(health(&target,target.id),remaining);
        if mode==Mode::FreeRoam{
            shared.request(&shooter,&format!("HITS {epoch} 1 p{}:200",target.id)).unwrap();assert_eq!(health(&target,target.id),0);
            shared.request(&target,&format!("HITS {epoch} 1 p{}:100",shooter.id)).unwrap();assert_eq!(health(&shooter,shooter.id),200);
        }
    }
}

#[test]
fn roleplay_rejects_self_damage_and_out_of_range_or_old_world_player_hits(){
    let server=bind(Mode::FreeRoam,2);let shared=&server.shared;
    let shooter=join(shared,&format!("JOIN {VERSION} guest shooter -")).unwrap();
    let target=join(shared,&format!("JOIN {VERSION} guest target -")).unwrap();
    for (member,x) in [(&shooter,0.0),(&target,1000.0)]{shared.request(member,"LOADED 0").unwrap();shared.request(member,&sync_fighting(0,1,x,200,0)).unwrap();}
    for frame in [format!("HITS 0 1 p{}:100",target.id),format!("HITS 0 1 p{}:100",shooter.id),format!("HITS 1 1 p{}:100",target.id)]{shared.request(&shooter,&frame).unwrap();}
    for member in [&shooter,&target]{let snapshot=parse_snapshot(&shared.request(member,"POLL").unwrap()).unwrap();let health=snapshot.players.into_iter().find(|player|player.id==member.id).and_then(|player|player.motion?.transform?.combat()).unwrap().health;assert_eq!(health,200);}
}
