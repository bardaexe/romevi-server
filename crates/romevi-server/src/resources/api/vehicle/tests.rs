// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `Vehicle` from scripts: made, read, changed, seated and deleted; the valet example.

use crate::resources::tests::{Fixture, player};
use crate::resources::{api::storage, host::Host};
use romevi_session::resource::Event;
use std::path::PathBuf;

#[test]
fn resources_create_read_change_seat_and_delete_vehicles() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "garage",
        "scripts = ['server.lua']",
        r#"
        local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0), 90.0)
        assert(car.Id >= 1048576)
        assert(car:Exists() and Entity.Get(car.Id + 1) == nil)
        assert(car.Kind == 'vehicle' and car.Model == 0x1234)
        local at = car:GetPosition()
        assert(at.x == 10.0 and at.y == 20.0 and at.z == 1.0)
        assert(math.abs(car:GetHeading() - 90.0) < 0.01)
        assert(car:GetSimulator() == nil)
        assert(car:GetCreator() == 'garage')
        assert(not car:IsFromStreets() and Entity.Get(1) == nil)
        assert(not car:IsLocked())
        car:SetLocked(true)
        assert(car:IsLocked())
        car:SetPosition(Vector3(1.0, 2.0, 3.0))
        assert(car:GetPosition().x == 1.0)
        car:SetEngineHealth(250.0)
        assert(car:GetEngineHealth() == 250.0)
        -- Its radio: nothing known, then a station by name or hash, off, the server's own.
        assert(car:GetRadioStation() == nil)
        assert(car:SetRadioStation('server') and car:GetRadioStation() == 'server')
        assert(car:SetRadioStation('off') and car:GetRadioStation() == 'off')
        assert(car:SetRadioStation('OFF') and car:GetRadioStation() == 'off')
        car:SetRadioStation('SOME_STATION')
        assert(car:GetRadioStation() == Hash.Of('SOME_STATION'))
        car:SetRadioStation(-2)
        assert(car:GetRadioStation() == 4294967294)
        assert(not pcall(car.SetRadioStation, car, -1))
        car:SetRadioStation(0x12345678)
        assert(car:GetRadioStation() == 0x12345678)
        assert(car:SetRadioStation(nil) and car:GetRadioStation() == nil)
        assert(not pcall(car.SetRadioStation, car, ''))
        assert(not pcall(car.SetRadioStation, car, 0))
        assert(not pcall(car.SetRadioStation, car, 4294967296))
        assert(not pcall(car.SetRadioStation, car, {}))
        -- How it drives: whole percent within limits; what is left out is the model's own.
        assert(car:GetHandling().power == 0 and car:GetHandling().grip == 0)
        assert(car:SetHandling({ power = 49.6, topSpeed = -20 }))
        assert(car:GetHandling().power == 50 and car:GetHandling().topSpeed == -20)
        assert(car:SetHandling({ grip = -30 }) and car:GetHandling().power == 0)
        assert(not pcall(car.SetHandling, car, { power = 201 }))
        assert(not pcall(car.SetHandling, car, { brakes = 5 }))
        assert(car:SetHandling() and car:GetHandling().grip == 0)
        -- Its alarm: started and ended by the server's word; a boolean only.
        assert(not car:IsAlarmOn())
        assert(car:SetAlarm(true) and car:IsAlarmOn())
        assert(not pcall(car.SetAlarm, car, 'yes'))
        assert(car:SetAlarm(false) and not car:IsAlarmOn())
        -- An emergency vehicle, that traffic gives way to; its radio stays as it was.
        assert(not car:IsEmergency())
        assert(car:SetEmergency(true) and car:IsEmergency())
        assert(car:GetRadioStation() == nil)
        assert(not pcall(car.SetEmergency, car, 'yes'))
        car:SetRadioStation('off')
        assert(car:SetEmergency(false) and not car:IsEmergency())
        assert(car:GetRadioStation() == 'off')
        car:SetRadioStation(nil)
        car:SetLifetime('forever')
        assert(not pcall(car.SetLifetime, car, 'never'))
        assert(car:GetOccupant(-1) == nil)
        -- A model by its name is its 64-bit key; a 32-bit name hash is no model key.
        local airbus = Vehicle.Create('airbus', Vector3(30.0, 20.0, 1.0))
        assert(airbus.Model == Hash.Model('airbus'))
        assert(airbus.Model == 0xEEBAE6AD3830E800)
        assert(Vehicle.Create(Hash.Model('airbus'), Vector3(40.0, 20.0, 1.0)).Model == Hash.Model('airbus'))
        assert(Vehicle.Create(Hash.Of('airbus'), Vector3(50.0, 20.0, 1.0)).Model ~= Hash.Model('airbus'))
        assert(not pcall(Vehicle.Create, '', Vector3(0.0, 0.0, 0.0)))
        assert(not pcall(Vehicle.Create, {}, Vector3(0.0, 0.0, 0.0)))
        for _, other in ipairs(Vehicle.All()) do
            if other ~= car then other:Delete() end
        end
        local all = Vehicle.All()
        assert(#all == 1 and all[1] == car)
        car:Destroy()
        assert(car:IsDestroyed() and car:GetEngineHealth() == -4000.0)
        assert(not pcall(Vehicle.Create, 0, Vector3(0.0, 0.0, 0.0)))
        Vehicle.OnEntering(function(vehicle, player, seat)
            if seat == -1 then return false end
        end)
        "#,
    );
    // A player is who asks for a seat.
    let mut host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["garage".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    host.players(vec![player(1)]);
    let runtime = &mut host.runtime;
    assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    let car = server.shared.vehicles()[0];
    let pending = |seat| crate::world::vehicles::Pending::Seat {
        player: romevi_session::PlayerId::new(1),
        connection: 1,
        entity: car,
        seat,
    };
    let mut hooks = crate::resources::hooks::EntityHooks::default();
    for (seat, refused) in [(-1, true), (0, false)] {
        let pending = pending(seat);
        let allowed = hooks.asked(runtime, Some(&server.shared), &pending.event(), 1);
        assert_eq!(!allowed, refused);
    }
    assert!(server.shared.delete_entity(car));
    assert!(server.shared.vehicles().is_empty());
}

/// A vehicle's engine lock, dirt and plate (protocol 29) from scripts: what each method answers
/// and raises.
#[test]
fn resources_lock_engines_set_dirt_and_plates() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "keys",
        "scripts = ['server.lua']",
        r#"
        local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        -- The engine lock: locking stops the engine, which cannot be started until unlocked.
        assert(not car:IsEngineLocked())
        assert(car:SetEngineOn(true) and car:IsEngineOn())
        assert(car:SetEngineLocked(true) and car:IsEngineLocked())
        assert(not car:IsEngineOn())
        local ok, why = car:SetEngineOn(true)
        assert(not ok and why == 'engine-locked' and not car:IsEngineOn())
        assert(car:SetEngineOn(false))
        -- The door locks are separate.
        assert(not car:IsLocked())
        assert(car:SetEngineLocked(false) and not car:IsEngineLocked())
        assert(car:SetEngineOn(true) and car:IsEngineOn())
        assert(not pcall(car.SetEngineLocked, car, 'yes'))
        assert(not pcall(car.SetEngineLocked, car))
        -- Dirt: none known, then a resource's, in steps of 0.005.
        assert(car:GetDirt() == nil)
        assert(car:SetDirt(0.35) and car:GetDirt() == 0.35)
        assert(car:SetDirt(1) and car:GetDirt() == 1.0)
        assert(car:SetDirt(0.1234) and car:GetDirt() == 0.125)
        assert(car:SetDirt(0) and car:GetDirt() == 0.0)
        assert(not pcall(car.SetDirt, car, -0.1))
        assert(not pcall(car.SetDirt, car, 1.5))
        assert(not pcall(car.SetDirt, car, 0 / 0))
        assert(not pcall(car.SetDirt, car, 'clean'))
        -- The tank: nothing known, then a resource's, in steps of 0.005.
        assert(car:GetFuel() == nil)
        assert(car:SetFuel(0.35) and car:GetFuel() == 0.35)
        assert(car:SetFuel(1) and car:GetFuel() == 1.0)
        assert(car:SetFuel(0) and car:GetFuel() == 0.0)
        assert(not pcall(car.SetFuel, car, -0.1))
        assert(not pcall(car.SetFuel, car, 1.5))
        assert(not pcall(car.SetFuel, car, 0 / 0))
        assert(not pcall(car.SetFuel, car, 'full'))
        -- The plate: none known, then a resource's, upper-cased; a text that is not one raises.
        assert(car:GetPlate() == nil)
        assert(car:SetPlate('rome vi') and car:GetPlate() == 'ROME VI')
        assert(car:SetPlate('12345678') and car:GetPlate() == '12345678')
        assert(car:SetPlate('A') and car:GetPlate() == 'A')
        assert(car:SetPlate('AB-12') and car:GetPlate() == 'AB-12')
        assert(car:SetPlate('        ') and car:GetPlate() == '        ')
        assert(not pcall(car.SetPlate, car, ''))
        assert(not pcall(car.SetPlate, car, 'ABCDEFGHI'))
        assert(not pcall(car.SetPlate, car, 'AB\tCD'))
        assert(not pcall(car.SetPlate, car, 'ÄB'))
        assert(not pcall(car.SetPlate, car, 12))
        assert(car:GetPlate() == '        ')
        -- A deleted car is gone.
        local other = Vehicle.Create(0x1234, Vector3(30.0, 20.0, 1.0))
        other:SetEngineLocked(true)
        other:SetDirt(0.5)
        other:SetPlate('GONE')
        other:Delete()
        local gone, reason = other:SetEngineLocked(false)
        assert(not gone and reason == 'gone' and not other:IsEngineLocked())
        gone, reason = other:SetDirt(0.5)
        assert(not gone and reason == 'gone' and other:GetDirt() == nil)
        gone, reason = other:SetFuel(0.5)
        assert(not gone and reason == 'gone' and other:GetFuel() == nil)
        gone, reason = other:SetPlate('GONE')
        assert(not gone and reason == 'gone' and other:GetPlate() == nil)
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["keys".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// Doors open and shut one by one through the server; a wreck's refuse; the game that drives it
/// is told to take up that door alone, and a player shutting it by hand is taken.
#[test]
fn doors_open_and_shut_one_by_one_and_the_driver_s_game_has_the_last_word() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "doors",
        "scripts = ['server.lua']",
        r#"
        local function fails(fn, ...) assert(not pcall(fn, ...)) end
        local car = Vehicle.Create('airbus', Vector3(10.0, 20.0, 1.0))
        assert(not car:IsDoorOpen(2) and #car:GetOpenDoors() == 0)
        assert(car:SetDoorOpen(2, true))
        assert(car:IsDoorOpen(2) and not car:IsDoorOpen(0))
        assert(car:SetDoorOpen(5, true) and car:SetDoorOpen(0, true))
        local open = car:GetOpenDoors()
        assert(#open == 3 and open[1] == 0 and open[2] == 2 and open[3] == 5)
        assert(car:SetDoorOpen(0, false) and not car:IsDoorOpen(0))
        -- A vehicle's further doors: up to 31.
        assert(car:SetDoorOpen(7, true) and car:SetDoorOpen(31, true) and car:IsDoorOpen(31))
        assert(car:SetDoorOpen(31, false) and car:IsDoorOpen(7))
        open = car:GetOpenDoors()
        assert(#open == 3 and open[1] == 2 and open[2] == 5 and open[3] == 7)
        for _, door in ipairs({ 32, -1 }) do
            fails(car.SetDoorOpen, car, door, true)
            fails(car.IsDoorOpen, car, door)
        end
        fails(car.SetDoorOpen, car, 1.5, true)
        fails(car.SetDoorOpen, car, 1, 'yes')
        fails(car.SetDoorOpen, car, 1)
        local wreck = Vehicle.Create('airbus', Vector3(30.0, 20.0, 1.0))
        assert(wreck:Destroy())
        local ok, why = wreck:SetDoorOpen(1, true)
        assert(ok == false and why == 'destroyed')
        wreck:Delete()
        ok, why = wreck:SetDoorOpen(1, true)
        assert(ok == false and why == 'gone')
        assert(not wreck:IsDoorOpen(1) and #wreck:GetOpenDoors() == 0)
        Resource.Export('Car', function() return car end)
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["doors".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    use romevi_session::entity::{PackedBody, Report, Take, take};
    let car = server.shared.vehicles()[0];
    let doors = |shared: &crate::app::Hub| shared.with_entity(car, |entity| entity.body.doors);
    assert_eq!(doors(&server.shared), Some(1 << 2 | 1 << 5 | 1 << 7));
    let mut lobby = server.shared.lobby.lock().unwrap();
    let driver = romevi_session::PlayerId::new(1);
    let now = std::time::Instant::now();
    lobby
        .entities
        .sit(
            driver,
            car,
            romevi_session::DRIVER,
            Some([10.0, 20.0, 1.0]),
            false,
            now,
        )
        .unwrap();
    let report = |entities: &crate::world::entities::Registry, open: u32| {
        let entity = entities.get(car).unwrap();
        let mut body = entity.body.unpack().unwrap();
        body.doors = open;
        Report {
            id: car,
            generation: entity.generation,
            body: PackedBody::pack(&body).unwrap(),
        }
    };
    let reported = report(&lobby.entities, 1 << 5);
    assert!(lobby.entities.report(driver, 1, &reported));
    drop(lobby);
    // The player shut doors 2 and 7 by hand: the server has them shut.
    assert_eq!(doors(&server.shared), Some(1 << 5));
    // A resource opens door 1: the driver's game takes that door up, and nothing else.
    assert!(
        server
            .shared
            .change_entity(car, Take::doors(1 << 1), |body| body.doors |= 1 << 1)
            .is_ok()
    );
    let told = server
        .shared
        .with_entity(car, |entity| entity.take)
        .unwrap();
    assert_eq!(told, Take::doors(1 << 1));
    assert!(!told.has(take::POSITION) && !told.has(take::VELOCITY));
}

/// Every method that changes a car tells the game that drives it to take up that change alone:
/// only `SetPosition` moves the car, and only `SetVelocity` changes how fast it goes.
#[test]
fn every_change_to_a_moving_car_is_taken_up_alone() {
    use romevi_session::entity::{EntityId, PackedBody, Report, Take, take};
    /// How fast the car drives, in metres a second, and how far it gets between two reports.
    const SPEED: f32 = 30.0;
    const STEP: f32 = 3.0;
    /// How far a packed coordinate may be from the one packed, in metres.
    const PACKED_WITHIN: f32 = 0.05;
    let changes = [
        ("SetBodyHealth(300)", Take::parts(take::BODY_HEALTH)),
        ("SetEngineHealth(400)", Take::parts(take::ENGINE_HEALTH)),
        ("SetEngineOn(false)", Take::parts(take::ENGINE)),
        ("SetHeading(90)", Take::parts(take::HEADING)),
        (
            "SetRotation(Vector3(0.0, 10.0, 90.0))",
            Take::parts(take::HEADING | take::TILT),
        ),
        ("SetDoorOpen(5, true)", Take::doors(1 << 5)),
        (
            "SetVelocity(Vector3(5.0, 0.0, 0.0))",
            Take::parts(take::VELOCITY),
        ),
        (
            "SetPosition(Vector3(50.0, 20.0, 1.0))",
            Take::parts(take::POSITION),
        ),
        (
            "Destroy()",
            Take::parts(take::ENGINE | take::ENGINE_HEALTH | take::BODY_HEALTH),
        ),
    ];
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let run = |name: &str, script: &str| {
        fixture.resource(name, "scripts = ['server.lua']", script);
        let host = Host::with_world(
            fixture.0.clone(),
            fixture.0.join(format!("{name}.sqlite")),
            vec![name.into()],
            Some(std::sync::Arc::downgrade(&server.shared)),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{name}: {:?}", host.failed);
        assert!(
            host.runtime.errors.is_empty(),
            "{name}: {:?}",
            host.runtime.errors
        );
        host
    };
    let _garage = run(
        "garage",
        "Vehicle.Create('airbus', Vector3(10.0, 20.0, 1.0))",
    );
    let car: EntityId = server.shared.vehicles()[0];
    let driver = romevi_session::PlayerId::new(1);
    server
        .shared
        .lobby
        .lock()
        .unwrap()
        .entities
        .sit(
            driver,
            car,
            romevi_session::DRIVER,
            Some([10.0, 20.0, 1.0]),
            false,
            std::time::Instant::now(),
        )
        .unwrap();
    // The driving game's report: a step further than the server has it, at speed.
    let drive_on = |sequence: u32| {
        let mut lobby = server.shared.lobby.lock().unwrap();
        let entity = lobby.entities.get(car).unwrap();
        let mut body = entity.body.unpack().unwrap();
        body.position[0] += STEP;
        body.velocity = [SPEED, 0.0, 0.0];
        let report = Report {
            id: car,
            generation: entity.generation,
            body: PackedBody::pack(&body).unwrap(),
        };
        assert!(lobby.entities.report(driver, sequence, &report));
        let after = lobby.entities.get(car).unwrap().body.unpack().unwrap();
        assert!((after.position[0] - body.position[0]).abs() < PACKED_WITHIN);
    };
    let mut hosts = Vec::new();
    for (index, (call, expected)) in changes.into_iter().enumerate() {
        drive_on(u32::try_from(index).unwrap() + 1);
        let script = format!("assert(Vehicle.All()[1]:{call})");
        hosts.push(run(&format!("change{index}"), &script));
        let told = server.shared.with_entity(car, |entity| entity.take);
        assert_eq!(told, Some(expected), "{call}");
    }
}

/// An entity is hidden until the resource lets go; a gone one answers `gone`.
#[test]
fn an_entity_is_hidden_until_the_resource_lets_go() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "hider",
        "scripts = ['server.lua']",
        r#"
        local car = Vehicle.Create('airbus', Vector3(10.0, 20.0, 1.0))
        assert(not car:IsHidden())
        assert(car:SetHidden(true) == true and car:IsHidden())
        assert(car:SetHidden(false) == true and not car:IsHidden())
        assert(not pcall(car.SetHidden, car, 'yes') and not pcall(car.SetHidden, car))
        assert(car:SetHidden(true) and car:Delete())
        local ok, why = car:SetHidden(true)
        assert(ok == false and why == 'gone' and not car:IsHidden())
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["hider".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// Parts by name with or without the shop prefix are the same part, and a model's upgrades come
/// from the shipped table.
#[test]
fn parts_drop_the_shop_prefix_and_upgrades_come_by_model() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "tuner",
        "scripts = ['server.lua']",
        r#"
        local car = Vehicle.Create('airbus', Vector3(10.0, 20.0, 1.0))
        assert(car:SetParts({ preset = 'vehiclepreset_some_version', parts = { 'vehiclemod_some_part', 'some_part', 'VEHICLEMOD_other_part' } }))
        local got = car:GetParts()
        assert(got.preset == Hash.Of('some_version'))
        assert(#got.parts == 2 and got.parts[1] == Hash.Of('some_part') and got.parts[2] == Hash.Of('other_part'))
        -- A name that is only the prefix is hashed as it is.
        assert(car:SetParts({ parts = { 'vehiclemod_' } }))
        assert(car:GetParts().parts[1] == Hash.Of('vehiclemod_'))
        -- A model with none: an empty table. One in the table: each slot lowest level first.
        assert(next(Vehicle.GetUpgrades('no_such_model')) == nil)
        local upgrades = Vehicle.GetUpgrades('akane')
        assert(upgrades.engine[1] == 'street_statmod_engine1' and upgrades.engine[#upgrades.engine] == 'street_statmod_engine4')
        assert(type(upgrades.induction.turbo) == 'table')
        assert(Vehicle.GetUpgrades(Hash.Model('akane')).engine[1] == 'street_statmod_engine1')
        assert(not pcall(Vehicle.GetUpgrades, ''))
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["tuner".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// Paint by the game's names, liveries and single parts: what each method answers and raises.
#[test]
fn resources_paint_vehicles_by_the_games_names() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "painter",
        "scripts = ['server.lua']",
        r#"
        local car = Vehicle.Create('airbus', Vector3(10.0, 20.0, 1.0))
        assert(car:GetAllParts() == nil and next(car:GetPaint()) == nil and car:GetLivery() == nil)
        -- Fields painted one after the other stay; one painted again is replaced.
        assert(car:SetPaint({ primary = 'iron_grey', primaryFinish = 'gloss' }))
        assert(car:SetPaint({ wheels = 'red', windowTint = 'black_50' }))
        assert(car:SetPaint({ primary = 'race_yellow' }))
        local paint = car:GetPaint()
        assert(paint.primary == 'race_yellow' and paint.primaryFinish == 'gloss')
        assert(paint.wheels == 'red' and paint.windowTint == 'black_50' and paint.secondary == nil)
        assert(car:SetPaint({ windowTint = false }) and car:GetPaint().windowTint == nil)
        -- What is not a paint raises and changes nothing.
        assert(not pcall(car.SetPaint, car, { primary = 'no_such_colour' }))
        assert(not pcall(car.SetPaint, car, { colour = 'red' }))
        assert(not pcall(car.SetPaint, car, { primary = 27 }))
        assert(not pcall(car.SetPaint, car, {}))
        assert(car:GetPaint().primary == 'race_yellow')
        -- The names, with their colour.
        local yellow
        for _, one in ipairs(Vehicle.GetPaints('primary')) do
            if one.name == 'race_yellow' then yellow = one.colour end
        end
        assert(yellow == 'D9A600' and #Vehicle.GetPaints('primaryFinish') == 40)
        assert(not pcall(Vehicle.GetPaints, 'bonnet'))
        -- Single parts.
        local before = #car:GetParts().parts
        assert(car:AddParts({ 'some_part', 0x1234 }) and #car:GetParts().parts == before + 2)
        assert(car:RemoveParts({ 'some_part' }) and #car:GetParts().parts == before + 1)
        assert(not pcall(car.AddParts, car, {}))
        -- Liveries, by layer.
        assert(car:SetLivery('some_livery') and car:SetLivery('some_livery_lyr2_x', 2))
        assert(car:GetLivery() == Hash.Of('some_livery') and car:GetLivery(2) == Hash.Of('some_livery_lyr2_x'))
        assert(car:SetLivery(nil) and car:GetLivery() == nil and car:GetLivery(2) ~= nil)
        assert(not pcall(car.SetLivery, car, 'some_livery', 3))
        car:Delete()
        local ok, why = car:SetPaint({ primary = 'red' })
        assert(not ok and why == 'gone' and car:GetPaint() == nil)
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["painter".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}

/// The vehicles example (`examples/resources/[examples]/valet`) starts as it is: the cars it
/// parked come back, and it refuses what its rules refuse.
#[test]
fn the_valet_example_brings_parked_cars_back_and_keeps_its_rules() {
    let examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/resources");
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let database = fixture.0.join("framework.sqlite");
    // What an earlier run saved with /park.
    storage::open(&database)
        .unwrap()
        .kept
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO resource_kvp VALUES ('valet', 'parked', ?1)",
            [r#"[{"model":4660,"x":100.0,"y":200.0,"z":30.0,"heading":90.0,"locked":true}]"#],
        )
        .unwrap();
    let mut host = Host::with_world(
        examples,
        database,
        vec!["valet".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let cars = server.shared.vehicles();
    assert_eq!(cars.len(), 1);
    let parked = server
        .shared
        .with_entity(cars[0], |car| {
            (car.model, car.position(), car.locked, car.orphan)
        })
        .unwrap();
    assert_eq!(
        parked,
        (
            4660,
            [100.0, 200.0, 30.0],
            true,
            crate::world::entities::Orphan::Keep
        )
    );
    let event = |name: &str, body: serde_json::Value| Event::new(name, vec![body]).unwrap();
    // The server's events reach the resource's hooks as the server hands them out.
    host.players(vec![player(1), player(2)]);
    let mut hooks = crate::resources::hooks::EntityHooks::default();
    let shared = Some(&*server.shared);
    // No cars brought in at the spawn; elsewhere they are.
    let proposed = |x: f64| {
        event(
            "romevi:vehicleProposed",
            serde_json::json!({"model": 1, "position": [x, -2730.0, 20.0], "heading": 0.0}),
        )
    };
    assert!(!hooks.asked(&mut host.runtime, shared, &proposed(-1020.0), 1));
    assert!(hooks.asked(&mut host.runtime, shared, &proposed(0.0), 1));
    // A locked car opens for its owner only.
    let car = cars[0].get();
    hooks.told(
        &mut host.runtime,
        shared,
        &event(
            "romevi:entityCreated",
            serde_json::json!({"entity": car, "kind": "vehicle", "model": 1, "creator": 1}),
        ),
        1,
    );
    let entering = event(
        "romevi:enteringVehicle",
        serde_json::json!({"vehicle": car, "seat": -1}),
    );
    assert!(!hooks.asked(&mut host.runtime, shared, &entering, 2));
    assert!(hooks.asked(&mut host.runtime, shared, &entering, 1));
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    host.stop_all();
}

/// A vehicle's broken parts (protocol 34) from scripts: what each method answers and raises.
#[test]
fn resources_break_and_repair_parts() {
    let fixture = Fixture::new();
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    fixture.resource(
        "garage",
        "scripts = ['server.lua']",
        r#"
        local function shown(car)
            local held = car:GetCondition()
            return table.concat(held.doorsOff, ',') .. '/' .. table.concat(held.tyresBurst, ',')
                .. '/' .. table.concat(held.windowsGone, ',')
        end
        local car = Vehicle.Create(0x1234, Vector3(10.0, 20.0, 1.0))
        assert(shown(car) == '//')
        -- The lists come back rising, each part once; a list left out is empty.
        assert(car:SetCondition({ doorsOff = { 5, 0, 5 }, tyresBurst = { 1 }, windowsGone = { 11, 2 } }))
        assert(shown(car) == '0,5/1/2,11')
        assert(car:SetCondition({ doorsOff = { 0 } }) and shown(car) == '0//')
        -- What GetCondition gives, SetCondition takes.
        local saved = car:GetCondition()
        assert(car:Repair() and shown(car) == '//')
        assert(car:GetBodyHealth() == 1000 and car:GetEngineHealth() == 1000)
        assert(car:SetCondition(saved) and shown(car) == '0//')
        -- A vehicle's further doors: up to 31.
        assert(car:SetCondition({ doorsOff = { 31, 6 } }) and shown(car) == '6,31//')
        assert(car:SetCondition(saved) and shown(car) == '0//')
        for _, bad in ipairs({
            { doorsOff = { 32 } }, { doorsOff = { -1 } }, { tyresBurst = { 6 } },
            { windowsGone = { 12 } }, { windowsGone = { 1.5 } }, { windowsGone = { 'left' } },
            { doorsOff = 1 }, { doors = { 1 } },
        }) do
            assert(not pcall(car.SetCondition, car, bad))
        end
        assert(not pcall(car.SetCondition, car))
        assert(shown(car) == '0//')
        -- A wreck stays one; a deleted car is gone.
        car:Destroy()
        local ok, why = car:Repair()
        assert(not ok and why == 'destroyed')
        ok, why = car:SetCondition({})
        assert(not ok and why == 'destroyed')
        car:Delete()
        ok, why = car:Repair()
        assert(not ok and why == 'gone')
        ok, why = car:SetCondition({})
        assert(not ok and why == 'gone' and shown(car) == '//')
        "#,
    );
    let host = Host::with_world(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        vec!["garage".into()],
        Some(std::sync::Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
}
