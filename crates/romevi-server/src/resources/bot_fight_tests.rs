// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Two headless players in a fight on a development server with a resource: no game anywhere, and
//! health, armour, shots, death and the next spawn all go their usual way.

use std::time::{Duration, Instant};

use romevi_link::Connection;
use romevi_link::headless::{Bot, Fire, Pilot, Plan, TICK};
use romevi_session::{DRIVER, action};

use crate::resources::tests::Fixture;

const PISTOL: u32 = 0x6370_1876;
/// The rounds the resource gives the shooter.
const ROUNDS: u32 = 50;
/// A server that does nothing for this long fails the test; a working one never waits for it.
const GIVE_UP: Duration = Duration::from_secs(60);
/// A pause between two steps, so that the server's own threads get their turn.
const PAUSE: Duration = Duration::from_millis(5);

/// The shooter gets a pistol and the target gets armour. The first hit is refused, and the target
/// is set to 80 less than the health its game reported, which only a player with health has.
const SCRIPT: &str = "
Player.OnJoining(function(player)
    local x = player.Name == 'target' and 10.0 or 0.0
    player:Spawn(Vector3(x, 5.0, 7.0), 0.0)
end)
Player.OnSpawned(function(player)
    if player.Name == 'shooter' then
        player:GiveWeapon(0x63701876, { ammo = 50 })
    else
        player:SetArmour(50)
    end
end)
local weakened = false
Player.OnDamaged(function(player)
    if weakened then return end
    weakened = true
    player:SetHealth(player:GetHealth() - 80)
    return false
end)
Player.OnDied(function(player) player:Spawn(Vector3(20.0, 5.0, 7.0), 0.0) end)
";

fn join(server: &crate::Server, name: &str, fire: Option<Fire>) -> Bot {
    let connection = Connection::join(server.local_addr().unwrap(), name, "").unwrap();
    let pilot = Pilot::new(Plan::Stand, [1.0, 1.0, 1.0]);
    let pilot = match fire {
        Some(fire) => pilot.shooting(fire),
        None => pilot,
    };
    Bot::enter(connection, pilot).unwrap()
}

/// A development server that runs `script`.
fn server(fixture: &Fixture, script: &str) -> crate::Server {
    fixture.resource("fight", "scripts = ['server.lua']", script);
    let server = crate::Server::bind_accounts(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server.set_accounts(
        crate::identity::auth::Auth::new(
            crate::store::accounts::Store::in_memory(),
            crate::identity::auth::portal::testing::keys(),
        )
        .unwrap(),
    );
    server.develop().unwrap();
    server
        .set_resource_list(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            vec!["fight".into()],
        )
        .unwrap();
    server.serve_in_background();
    server
}

#[test]
fn a_bot_shoots_another_which_dies_and_is_spawned_again() {
    let fixture = Fixture::new();
    let server = server(&fixture, SCRIPT);
    let mut target = join(&server, "target", None);
    let fire = Fire {
        target: target.player_id(),
        every: TICK * 10,
    };
    let mut shooter = join(&server, "shooter", Some(fire));
    let mut told: Vec<String> = Vec::new();
    let started = Instant::now();
    let mut step = 0;
    let died = format!("died, by {}", shooter.player_id().get());
    // Until the target was killed, and is alive on the server where it was spawned again.
    let id = target.player_id();
    let dead = || {
        server
            .shared
            .world(|world| world.seats[&id].standing.dead())
    };
    let again = "spawned at (20.0, 5.0, 7.0)";
    while dead() || !told.iter().any(|note| note == again) {
        assert!(started.elapsed() < GIVE_UP, "no fight: {told:#?}");
        target.step(TICK * step).unwrap();
        shooter.step(TICK * step).unwrap();
        told.extend(target.notes());
        step += 1;
        std::thread::sleep(PAUSE);
    }
    let place = |wanted: &str| {
        told.iter()
            .position(|note| note.starts_with(wanted))
            .unwrap_or_else(|| panic!("{wanted}: {told:#?}"))
    };
    // The resource's word first (200 less 80), then the armour goes, then the health.
    assert!(place("armour is 50") < place("health is 120, armour 50"));
    assert!(place("health is 120, armour 50") < place("health is 120, armour 0 (by"));
    assert!(place("health is 120, armour 0 (by") < place(&died));
    assert!(place(&died) < place(again));
    let rounds = server
        .shared
        .world(|world| world.ammo(shooter.player_id(), PISTOL));
    assert!(rounds.is_some_and(|left| left < ROUNDS), "{rounds:?}");
}

/// The target sits at the wheel of a car when it is shot, and comes back somewhere else.
const IN_A_CAR: &str = "
Player.OnJoining(function(player)
    local x = player.Name == 'target' and 10.0 or 0.0
    player:Spawn(Vector3(x, 5.0, 7.0), 0.0)
end)
local seated = false
Player.OnSpawned(function(player)
    if player.Name == 'shooter' then
        player:GiveWeapon(0x63701876, { ammo = 50 })
    elseif not seated then
        seated = true
        local car = Vehicle.Create(0x99, Vector3(10.0, 5.0, 7.0))
        player:PutInVehicle(car, -1)
    end
end)
Player.OnDied(function(player)
    Thread.Wait(1500)
    player:Spawn(Vector3(20.0, 5.0, 7.0), 0.0)
end)
";

#[test]
fn a_bot_killed_at_the_wheel_lies_there_for_all_to_see_until_it_is_spawned() {
    let fixture = Fixture::new();
    let server = server(&fixture, IN_A_CAR);
    let mut target = join(&server, "target", None);
    let id = target.player_id();
    let fire = Fire {
        target: id,
        every: TICK * 10,
    };
    let mut shooter = join(&server, "shooter", Some(fire));
    let mut told: Vec<String> = Vec::new();
    let started = Instant::now();
    let (mut step, mut seen_dead_in_seat) = (0, false);
    let seat = || {
        server
            .shared
            .world(|world| world.entities.seat_of(id).map(|(_, seat)| seat))
    };
    let again = "spawned at (20.0, 5.0, 7.0)";
    while seat().is_some() || !told.iter().any(|note| note == again) {
        assert!(started.elapsed() < GIVE_UP, "no fight: {told:#?}");
        target.step(TICK * step).unwrap();
        shooter.step(TICK * step).unwrap();
        told.extend(target.notes());
        // What the shooter's game is shown of the target.
        let shown = shooter
            .view()
            .and_then(|view| view.players.iter().find(|(seen, _)| *seen == id)?.1);
        seen_dead_in_seat |= shown.is_some_and(|pose| {
            let motion = pose.action();
            motion.has(action::DEAD)
                && motion.has(action::IN_VEHICLE)
                && pose.ride().is_some_and(|ride| ride.seat == DRIVER)
        });
        step += 1;
        std::thread::sleep(PAUSE);
    }
    let died = format!("died, by {}", shooter.player_id().get());
    assert!(told.contains(&died), "{told:#?}");
    assert!(seen_dead_in_seat, "{told:#?}");
}
