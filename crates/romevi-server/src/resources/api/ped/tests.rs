// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Ped`, `Object`, `Pickup`, `Door` and `RelationshipGroup` from scripts; the compound example.

use crate::resources::tests::{Fixture, player};
use crate::resources::{api::storage, host::Host};
use romevi_script::Runtime;
use romevi_session::resource::Event;
use std::path::PathBuf;

/// The ped and object functions (phase 4): peds made, changed, tasked and grouped; props,
/// doors and pickups; limits; what a resource made leaves with it.
#[test]
fn resources_create_and_command_peds_and_objects() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .shared
        .convars
        .write()
        .unwrap()
        .insert("resource_ped_limit".into(), "2".into());
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new();
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "guards",
        "scripts = ['server.lua']",
        r#"
        local guard = Ped.Create(0x1234, Vector3(10.0, 20.0, 1.0), 45.0)
        assert(guard.Id >= 1048576 and guard.Kind == 'ped')
        assert(guard.Model == 0x1234 and guard:GetPosition().x == 10.0)
        assert(guard:GetHealth() == 200 and guard:GetMaxHealth() == 200)
        guard:SetMaxHealth(300)
        guard:SetHealth(250)
        assert(guard:GetHealth() == 250 and guard:GetMaxHealth() == 300)
        guard:SetArmour(40)
        assert(guard:GetArmour() == 40)
        guard:GiveWeapon(-1716589765)
        assert(guard:GetWeapon() == 2578377531)
        guard:SetInvincible(true)
        assert(guard:IsInvincible())
        local group = RelationshipGroup.Create('GUARDS')
        assert(group.Hash == Hash.Of('GUARDS'))
        guard:SetGroup(group)
        assert(guard:GetGroup() == group)
        local players = RelationshipGroup.Create('PLAYER')
        group:SetFeeling(players, 'hate')
        assert(group:GetFeeling(players) == 'hate')
        assert(not pcall(group.SetFeeling, group, group, 'love'))
        group:ClearFeeling(players)
        assert(group:GetFeeling(players) == nil)
        guard:GoTo(Vector3(15.0, 20.0, 1.0), 2.0)
        local task, number, ended = guard:GetTask()
        assert(task == 'goTo' and number == 1 and not ended)
        guard:TurnTo(-90.0)
        assert(guard:GetTask() == 'turn')
        guard:RideWith(3)
        assert(guard:GetTask() == 'ride')
        assert(not pcall(guard.RideWith, guard, 'someone'), 'a player or their id')
        guard:SetPosition(Vector3(11.0, 20.0, 1.0))
        assert(guard:GetTask() == 'stand', 'a place ends the ride')
        guard:Wander()
        guard:Attack(3)
        guard:PlayAnimation('amb@world', 'idle', { flags = 1 })
        assert(select(2, guard:GetTask()) == 7)
        assert(not pcall(guard.Attack, guard, guard), 'not itself')
        local car = Vehicle.Create(0x99, Vector3(10.0, 25.0, 1.0))
        guard:EnterVehicle(car, -1)
        assert(car:GetOccupant(-1) == guard)
        local driver = Ped.CreateInVehicle('s_m_x_aa_airlineattendant_00', car, 0)
        assert(car:GetOccupant(0) == driver)
        assert(driver.Model == Hash.Model('s_m_x_aa_airlineattendant_00'))
        -- Two peds is this resource's limit.
        assert(not pcall(Ped.Create, 0x1234, Vector3(0.0, 0.0, 0.0), 0.0))
        guard:LeaveVehicle()
        assert(car:GetOccupant(-1) == nil)
        local peds = Ped.All()
        assert(#peds == 2)
        -- The game's second and third flag sets (its animation task's AI and IK flags), after
        -- the first, and the blends: the blend out left to its default.
        driver:PlayAnimation('amb@world', 'idle', {
            duration = 2000, flags = 1, aiFlags = 1, ikFlags = 0x8000, blendInDuration = 250,
        })
        assert(not pcall(driver.PlayAnimation, driver, 'amb@world', 'idle', { blendInDuration = 10001 }))
        assert(not pcall(driver.PlayAnimation, driver, 'amb@world', 'idle', { blendOutDuration = 0.5 }))
        -- The game's longest names fit; longer ones do not.
        assert(not pcall(driver.PlayAnimation, driver, string.rep('d', 129), 'idle'))
        driver:SetHealth(0)
        assert(driver:IsDead())

        local crate = Object.Create('prop_am_barrier_rope_01c', Vector3(1.0, 2.0, 3.0))
        assert(crate.Kind == 'object' and not crate:IsFrozen())
        assert(crate.Model == 0x0CEE2D4BBA4C2556)
        crate:SetFrozen(true)
        assert(crate:IsFrozen())
        assert(Door.Get('compound_gate') == nil)
        local door = Door.Add('compound_gate', 0x66, Vector3(4.0, 5.0, 6.0))
        assert(Door.Get('compound_gate') == door and not door:IsLocked())
        door:SetLocked(true)
        assert(door:IsLocked())
        assert(not pcall(door.SetLocked, door, 7), 'locked or not')
        -- Added again, it is the same door somewhere else, unlocked.
        assert(Door.Add('compound_gate', 0x66, Vector3(4.0, 5.0, 7.0)) == door)
        assert(not door:IsLocked())
        assert(not pcall(Door.Add, '', 0x66, Vector3(4.0, 5.0, 6.0)), 'a door has a name')
        local pickup = Pickup.Create(0x77, Vector3(7.0, 8.0, 9.0), 30000)
        assert(pickup:IsAvailable() and Pickup.Get(crate.Id) == nil)
        assert(not pcall(Pickup.Create, 0x77, Vector3(0.0, 0.0, 0.0), -1))
        -- A door is the map's, not an object of the resource's.
        assert(#Object.All() == 2 and #Door.All() == 1)
        local kept = Vehicle.Create(0x99, Vector3(30.0, 25.0, 1.0))
        kept:SetLifetime('forever')
        "#,
    );
    let bundles = crate::resources::catalog::load_selected(&fixture.0, &["guards".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let shared = &server.shared;
    assert_eq!(
        shared.entities_of(romevi_session::entity::Kind::Ped).len(),
        2
    );
    let animations: Vec<_> = shared
        .entities_of(romevi_session::entity::Kind::Ped)
        .into_iter()
        .filter_map(|id| shared.with_entity(id, |e| e.ped().cloned()).flatten())
        .filter_map(|ped| match ped.task {
            romevi_session::entity::Task::Animation {
                flags,
                duration,
                ai_flags,
                ik_flags,
                blend_in_ms,
                blend_out_ms,
                ..
            } => Some((
                flags,
                duration,
                ai_flags,
                ik_flags,
                blend_in_ms,
                blend_out_ms,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(animations, [(1, 2000, 1, 0x8000, 250, 125)]);
    let group = romevi_natives::joaat("GUARDS");
    let relations = shared.world(|world| world.relations.clone());
    assert_eq!(
        relations.groups.get(&group).map(String::as_str),
        Some("GUARDS")
    );
    // The resource stops: everything it made goes but what it keeps by its orphan mode.
    shared.resource_stopped("guards");
    assert!(
        shared
            .entities_of(romevi_session::entity::Kind::Ped)
            .is_empty()
    );
    assert!(
        shared
            .entities_of(romevi_session::entity::Kind::Object)
            .is_empty()
    );
    let kept = shared.vehicles();
    assert_eq!(kept.len(), 1, "the vehicle it keeps stays");
    assert_eq!(shared.with_entity(kept[0], |e| e.position()[0]), Some(30.0));
}

/// The compound example (`examples/resources/[examples]/compound`) starts as it is: guards on
/// patrol in their group, the door locked, pickups refused while a guard stands.
#[test]
fn the_compound_example_guards_its_door_and_pickups() {
    use romevi_session::entity::{Kind, Role, Task, object_flag};
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let mut host = Host::with_world(
        examples,
        fixture.0.join("framework.sqlite"),
        vec!["compound".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let shared = &server.shared;
    let guards = shared.entities_of(Kind::Ped);
    assert_eq!(guards.len(), 3);
    let group = romevi_natives::joaat("COMPOUND_GUARDS");
    for guard in &guards {
        let detail = shared
            .with_entity(*guard, |e| e.ped().cloned())
            .flatten()
            .unwrap();
        assert_eq!(detail.group, group);
        assert_eq!(
            detail.weapon,
            romevi_natives::joaat("WEAPONSPEC_PISTOL_SERVICE_DEFAULT")
        );
        assert!(matches!(detail.task, Task::GoTo { .. }));
    }
    let objects = shared.entities_of(Kind::Object);
    let roles: Vec<(Role, u8)> = objects
        .iter()
        .filter_map(|id| shared.with_entity(*id, |e| e.object().copied()).flatten())
        .map(|object| (object.role, object.flags & object_flag::LOCKED))
        .collect();
    assert_eq!(
        roles
            .iter()
            .filter(|(role, _)| *role == Role::Pickup)
            .count(),
        2
    );
    assert!(roles.contains(&(Role::Door, object_flag::LOCKED)));
    let pickup = objects
        .iter()
        .copied()
        .find(|id| {
            shared
                .with_entity(*id, |e| e.object().is_some_and(|o| o.role == Role::Pickup))
                .unwrap_or(false)
        })
        .unwrap();
    let picking = crate::world::vehicles::Pending::Pickup {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        entity: pickup,
        model: 0,
    };
    // The server's events reach the resource's hooks as the server hands them out.
    host.players(vec![player(1)]);
    let mut hooks = crate::resources::hooks::EntityHooks::default();
    assert!(
        !hooks.asked(&mut host.runtime, Some(shared), &picking.event(), 1),
        "nothing is taken while a guard stands"
    );
    // A guard at the end of its walk goes back.
    let event = |name: &str, body: serde_json::Value| Event::new(name, vec![body]).unwrap();
    let before = shared
        .with_entity(guards[0], |e| e.ped().map(|p| p.task_number))
        .flatten();
    hooks.told(
        &mut host.runtime,
        Some(shared),
        &event(
            "romevi:pedTaskEnded",
            serde_json::json!({"ped": guards[0].get(), "task": "goTo", "number": 1}),
        ),
        0,
    );
    let after = shared
        .with_entity(guards[0], |e| e.ped().map(|p| p.task_number))
        .flatten();
    assert_eq!(after, before.map(|n| n + 1));
    // The last guard down opens the door.
    for guard in &guards {
        hooks.told(
            &mut host.runtime,
            Some(shared),
            &event(
                "romevi:pedDied",
                serde_json::json!({"ped": guard.get(), "killer": null, "weapon": 0}),
            ),
            0,
        );
    }
    let door = objects
        .iter()
        .copied()
        .find(|id| {
            shared
                .with_entity(*id, |e| e.object().is_some_and(|o| o.role == Role::Door))
                .unwrap_or(false)
        })
        .unwrap();
    let locked = shared
        .with_entity(door, |e| e.object().map(|o| o.flags & object_flag::LOCKED))
        .flatten();
    assert_eq!(locked, Some(0));
    assert!(hooks.asked(&mut host.runtime, Some(shared), &picking.event(), 1));
}

/// A ped's skin from a script: set, read back, refused for another model and taken away.
#[test]
fn a_ped_wears_a_skin_of_its_own_model_until_it_is_taken_away() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "tailor",
        "scripts = ['server.lua']",
        r#"
        local guard = Ped.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        assert(guard:GetSkin() == nil)
        assert(guard:SetSkin({ model = 0x1234, pieces = { 'jacket', 7 }, variants = { jacket = 3 }, height = 172 }))
        local skin = guard:GetSkin()
        assert(skin.model == 0x1234 and #skin.pieces == 2 and skin.pieces[1] == Hash.Of('jacket'))
        assert(skin.variants[Hash.Of('jacket')] == 3)
        assert(skin.height == 172)
        -- Another model's skin, and no skin, raise.
        assert(not pcall(guard.SetSkin, guard, { model = 0x5678, pieces = { 7 } }))
        assert(not pcall(guard.SetSkin, guard, { model = 0x1234, pieces = { 7, 7 } }))
        assert(guard:ClearSkin())
        assert(guard:GetSkin() == nil)
        guard:Delete()
        local ok, why = guard:SetSkin({ model = 0x1234, pieces = { 7 } })
        assert(not ok and why == 'gone')
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["tailor".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// A ped brought back from a script: a living one is refused, a dead one lives with the health
/// given and stands; `Ped.OnRevived` hears it.
#[test]
fn a_dead_ped_is_revived_and_a_living_one_is_refused() {
    use romevi_session::entity::Kind;
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "medic",
        "scripts = ['server.lua']",
        r#"
        local guard = Ped.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        local ok, why = guard:Revive()
        assert(not ok and why == 'alive', tostring(why))
        assert(guard:SetHealth(0))
        assert(guard:IsDead())
        assert(guard:Revive(150))
        assert(not guard:IsDead())
        assert(guard:GetHealth() == 150)
        assert(guard:GetTask() == 'stand')
        assert(not pcall(guard.Revive, guard, 0))
        local gone = Ped.Create(0x1234, Vector3(12.0, 20.0, 1.0))
        gone:Delete()
        ok, why = gone:Revive()
        assert(not ok and why == 'gone')
        Ped.OnRevived(function(ped)
            assert(ped == guard)
            ped:SetMaxHealth(77)
        end)
        "#,
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["medic".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let shared = &server.shared;
    let guard = shared.entities_of(Kind::Ped)[0];
    let mut hooks = crate::resources::hooks::EntityHooks::default();
    let revived = Event::new(
        "romevi:pedRevived",
        vec![serde_json::json!({"ped": guard.get()})],
    )
    .unwrap();
    hooks.told(&mut host.runtime, Some(shared), &revived, 0);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let max = shared.with_entity(guard, |e| e.health().1);
    assert_eq!(max, Some(77.0));
}

/// A ped told to flee from someone or to cower, from a script: on foot only, from someone who is
/// there, never from itself or a vehicle.
#[test]
fn a_ped_flees_from_someone_or_cowers_on_foot() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let db = storage::open(&fixture.0.join("framework.sqlite")).unwrap();
    let mut runtime = Runtime::new();
    storage::install(
        &mut runtime,
        db,
        Some(std::sync::Arc::downgrade(&server.shared)),
    );
    fixture.resource(
        "crowd",
        "scripts = ['server.lua']",
        r#"
        local walker = Ped.Create(0x1234, Vector3(10.0, 20.0, 1.0), 45.0)
        local robber = Ped.Create(0x1234, Vector3(12.0, 20.0, 1.0), 0.0)
        assert(walker:Flee(robber))
        local task, number = walker:GetTask()
        assert(task == 'flee' and number == 1)
        assert(walker:Flee(robber.Id))
        assert(walker:Cower())
        assert(walker:GetTask() == 'cower')
        -- Nobody by that id is here.
        local done, why = walker:Flee(42)
        assert(not done and why == 'gone', why)
        assert(not pcall(walker.Flee, walker, walker), 'not from itself')
        assert(not pcall(walker.Flee, walker, 'someone'), 'a player or a ped')
        local car = Vehicle.Create(0x99, Vector3(10.0, 25.0, 1.0))
        assert(not pcall(walker.Flee, walker, car), 'not from a vehicle')
        -- In a vehicle it does neither.
        walker:PutInVehicle(car, 0)
        done, why = walker:Flee(robber)
        assert(not done and why == 'in-vehicle', why)
        done, why = walker:Cower()
        assert(not done and why == 'in-vehicle', why)
        -- Dead, it does nothing more.
        robber:SetHealth(0)
        done, why = robber:Cower()
        assert(not done and why == 'dead', why)
        "#,
    );
    let bundles = crate::resources::catalog::load_selected(&fixture.0, &["crowd".into()]).bundles;
    runtime.start(&bundles[0].scripts).unwrap();
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
}

/// A ped told to drive, from a script: only at the wheel; `GetTask` names the drive; leaving the
/// seat or dying ends it, and `Ped.OnTaskEnded` hears it.
#[test]
fn a_ped_at_the_wheel_drives_until_it_leaves_the_seat_or_dies() {
    use crate::world::entities::holder;
    use romevi_session::entity::{Kind, Task, ped_flag};
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "chauffeurs",
        "scripts = ['server.lua']",
        r#"
        local car = Vehicle.Create(0x99, Vector3(10.0, 25.0, 1.0))
        local driver = Ped.CreateInVehicle(0x1234, car)
        local rider = Ped.CreateInVehicle(0x1234, car, 0)
        local walker = Ped.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        for _, ped in ipairs({ walker, rider }) do
            local ok, why = ped:Drive()
            assert(not ok and why == 'not-driving', tostring(why))
            ok, why = ped:DriveTo(Vector3(100.0, 0.0, 1.0))
            assert(not ok and why == 'not-driving', tostring(why))
        end
        assert(driver:Drive())
        local task, number, ended = driver:GetTask()
        assert(task == 'drive' and not ended, tostring(task))
        assert(driver:Drive(20) and select(2, driver:GetTask()) == number + 1)
        assert(not pcall(driver.Drive, driver, 61), 'too fast')
        assert(not pcall(driver.Drive, driver, 'fast'), 'a number')
        local van = Vehicle.Create(0x99, Vector3(20.0, 25.0, 1.0))
        local courier = Ped.CreateInVehicle(0x1234, van, -1)
        assert(courier:DriveTo(Vector3(100.0, 0.0, 1.0), { speed = 20, stopRange = 10 }))
        assert(courier:GetTask() == 'driveTo')
        local there = Vector3(100.0, 0.0, 1.0)
        assert(not pcall(courier.DriveTo, courier, there, { stopRange = 4 }), 'too near')
        assert(not pcall(courier.DriveTo, courier, there, { speed = 0.5 }), 'too slow')
        assert(not pcall(courier.DriveTo, courier, there, { stoprange = 10 }), 'no such option')
        assert(not pcall(courier.DriveTo, courier, 'there'), 'a position')
        assert(not pcall(courier.DriveTo, courier, Vector3(99999.0, 0.0, 1.0)), 'off the map')
        assert(courier:GetTask() == 'driveTo')
        Ped.OnTaskEnded(function(ped, name)
            if name == 'drive' then ped:SetMaxHealth(77) end
            if name == 'driveTo' then ped:SetMaxHealth(78) end
        end)
        courier:SetHealth(0)
        "#,
    );
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["chauffeurs".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let shared = &server.shared;
    let task_of = |name: &str| {
        shared.entities_of(Kind::Ped).into_iter().find(|ped| {
            shared.with_entity(*ped, |entity| entity.ped().map(|p| p.task.name()))
                == Some(Some(name))
        })
    };
    let (driver, courier) = (task_of("drive").unwrap(), task_of("driveTo").unwrap());
    assert!(
        shared.with_entity(driver, |entity| matches!(
            entity.ped().map(|p| &p.task),
            Some(Task::Drive { speed: 2000, .. })
        )) == Some(true)
    );
    shared.world(|world| world.entities.leave(holder(driver)));
    let decisions = shared.world(|world| world.keep_drivers());
    let mut hooks = crate::resources::hooks::EntityHooks::default();
    for (_, event) in &decisions.resources {
        hooks.told(&mut host.runtime, Some(shared), event, 0);
    }
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let max = |ped| shared.with_entity(ped, |entity| entity.health().1);
    assert_eq!((max(driver), max(courier)), (Some(77.0), Some(78.0)));
    let ended = shared.with_entity(driver, |entity| {
        entity.ped().unwrap().flags & ped_flag::TASK_ENDED != 0
    });
    assert_eq!(ended, Some(true));
    assert!(
        shared
            .world(|world| world.keep_drivers())
            .resources
            .is_empty()
    );
}
