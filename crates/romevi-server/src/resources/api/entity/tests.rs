// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The entity classes of the scripting API (`Entity`, `Vehicle`, `Ped`, `Object`, `Pickup`,
//! `Door`, `RelationshipGroup`) as resources use them: real resources started in a runtime with
//! the server's entities, their hooks fired from the server's events by `EntityHooks`, and the
//! runtime ticked by hand so handlers that wait go on.
use crate::resources::{api::storage, hooks::EntityHooks};
use crate::world::entities::Removal;
use romevi_script::{Outbound, Runtime, ScriptPlayer};
use romevi_session::{
    PlayerId,
    entity::{EntityId, Kind},
    resource::Event,
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A folder of resources and a server whose entities they use.
struct World {
    root: PathBuf,
    server: crate::Server,
    runtime: Runtime,
}

impl World {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-entity-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let mut runtime = Runtime::new();
        let db = storage::open(&root.join("framework.sqlite")).unwrap();
        storage::install(
            &mut runtime,
            db,
            Some(std::sync::Arc::downgrade(&server.shared)),
        );
        Self {
            root,
            server,
            runtime,
        }
    }

    /// Start resources: each a name, its manifest's extra lines and its script.
    fn start(&mut self, resources: &[(&str, &str)]) {
        for (name, script) in resources {
            let folder = self.root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
            std::fs::write(folder.join("server.lua"), script).unwrap();
        }
        let names: Vec<String> = resources.iter().map(|(n, _)| (*n).to_owned()).collect();
        let loaded = crate::resources::catalog::load_selected(&self.root, &names);
        for name in &names {
            let bundle = loaded
                .bundles
                .iter()
                .find(|bundle| &bundle.scripts.info.name == name)
                .unwrap();
            self.runtime.start(&bundle.scripts).unwrap();
        }
        self.clean();
    }

    fn clean(&self) {
        assert!(self.runtime.errors.is_empty(), "{:#?}", self.runtime.errors);
    }

    fn tick(&mut self, ms: u64) {
        self.runtime
            .tick(Duration::from_millis(ms), Duration::from_millis(100));
    }

    /// What the resources printed since the last call.
    fn printed(&mut self) -> Vec<String> {
        self.runtime
            .drain()
            .into_iter()
            .filter_map(|out| match out {
                Outbound::Log { message, .. } => Some(message),
                _ => None,
            })
            .collect()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([0.0, 0.0, 10.0]),
        admin: false,
        account: None,
        dead: Some(false),
        health: Some(200.0),
    }
}

/// What the tests' scripts share: numbers out of what may be a `Bucket` or a `Player`, and
/// floats compared loosely.
const HELPERS: &str = r#"
local function number(value) if type(value) == 'number' then return value end return value.Id end
local function near(a, b) return math.abs(a - b) < 0.01 end
local function fails(pattern, fn, ...)
    local ok, why = pcall(fn, ...)
    assert(not ok, 'expected an error like ' .. pattern)
    assert(tostring(why):find(pattern, 1, true), tostring(why))
end
"#;

fn script(body: &str) -> String {
    format!("{HELPERS}\n{body}")
}

#[test]
fn vehicles_are_created_read_changed_and_deleted_as_objects() {
    let mut world = World::new();
    world.start(&[(
        "garage",
        &script(
            r#"
        local car = Vehicle.Create('airbus', Vector4(10.0, 20.0, 1.0, 90.0))
        assert(car.Id >= 1048576 and car.Kind == 'vehicle' and car.Model == Hash.Model('airbus'))
        assert(Vehicle.Get(car.Id) == car and Entity.Get(car.Id) == car, 'one object per entity')
        assert(tostring(car) == 'Vehicle ' .. car.Id)
        assert(car:Exists())
        assert(car:GetPosition() == Vector3(10.0, 20.0, 1.0) and near(car:GetHeading(), 90))
        assert(car:SetPosition({ x = 1.0, y = 2.0, z = 3.0 }) == true)
        assert(car:GetPosition() == Vector3(1.0, 2.0, 3.0))
        assert(car:SetPosition(Vector4(4.0, 5.0, 6.0, 7.0)) and car:GetPosition() == Vector3(4.0, 5.0, 6.0))
        assert(car:SetHeading(45) and near(car:GetHeading(), 45))
        assert(car:SetVelocity(Vector3(3.0, 4.0, 0.0)))
        local v = car:GetVelocity()
        assert(near(v.x, 3) and near(v.y, 4) and near(car:GetSpeed(), 5))
        assert(number(car:GetBucket()) == 0)
        assert(car:SetBucket(3) and number(car:GetBucket()) == 3)
        assert(car:SetBucket(0))
        assert(car:GetCreator() == 'garage' and car:GetSimulator() == nil and not car:IsFromStreets())
        assert(car:SetLifetime('creator') and car:SetLifetime('forever') and car:SetLifetime('resource'))
        fails("must be 'resource', 'creator' or 'forever'", car.SetLifetime, car, 'never')

        assert(car:GetEngineHealth() == 1000 and car:GetBodyHealth() == 1000)
        assert(car:SetEngineHealth(250) and car:GetEngineHealth() == 250)
        assert(car:SetBodyHealth(500) and car:GetBodyHealth() == 500)
        fails('must be from 0 to 1000', car.SetBodyHealth, car, 2000)
        fails('must be from -4000 to 1000', car.SetEngineHealth, car, -5000)
        assert(not car:IsEngineOn() and car:SetEngineOn(true) and car:IsEngineOn())
        assert(car:SetEngineOn(false) and not car:IsEngineOn())
        assert(not car:IsLocked() and car:SetLocked(true) and car:IsLocked())
        assert(car:SetLocked(false) and not car:IsLocked())
        assert(car:GetOccupant(-1) == nil and car:GetOccupant(0) == nil)
        fails('must be from -1 (the driver) to 15', car.GetOccupant, car, 16)

        -- Mistakes raise, naming what to write.
        fails("a model's name or its 64-bit key", Vehicle.Create, '', Vector3(0, 0, 0))
        fails('off the map', Vehicle.Create, 'airbus', Vector3(1.0e6, 0, 0))
        fails('call it on a vehicle, with a colon: vehicle:GetEngineHealth(...)', function() return Vehicle.GetEngineHealth end)
        fails('call it on a vehicle, with a colon', Vehicle.Get(car.Id).GetEngineHealth)
        fails("Did you mean 'Model'?", function() return car.model end)
        fails('properties are read-only', function() car.Id = 3 end)
        fails('must be a Vector3', car.SetPosition, car, 'here')

        local other = Vehicle.Create(Hash.Model('airbus'), Vector3(30.0, 20.0, 1.0), 10.0)
        local all = Vehicle.All()
        assert(#all == 2 and all[1] == car and all[2] == other)
        assert(#Entity.All() == 2 and Entity.All()[2] == other)
        assert(not other:IsDestroyed() and other:Destroy() and other:IsDestroyed())
        assert(other:GetEngineHealth() == -4000)
        assert(other:Delete() and not other:Exists() and other:Delete() == false)

        -- Gone: properties still read, the rest says so without an error.
        assert(other.Kind == 'vehicle' and other.Model == Hash.Model('airbus'))
        assert(other:GetPosition() == nil and other:GetHeading() == nil and other:GetSpeed() == nil)
        assert(other:GetEngineHealth() == nil and not other:IsLocked() and not other:IsEngineOn())
        assert(other:GetBucket() == nil and other:GetCreator() == nil and other:GetOccupant(-1) == nil)
        for _, call in ipairs({
            function() return other:SetLocked(true) end,
            function() return other:SetPosition(Vector3(0, 0, 0)) end,
            function() return other:SetHeading(1) end,
            function() return other:SetVelocity(Vector3(0, 0, 0)) end,
            function() return other:SetBucket(1) end,
            function() return other:SetLifetime('forever') end,
            function() return other:SetEngineHealth(1) end,
            function() return other:SetBodyHealth(1) end,
            function() return other:SetEngineOn(true) end,
            function() return other:Destroy() end,
        }) do
            local ok, why = call()
            assert(ok == false and why == 'gone')
        end
        assert(Vehicle.Get(other.Id) == nil and Entity.Get(other.Id) == nil and Vehicle.Get(1) == nil)
        Resource.Export('Car', function() return car end)
        "#,
        ),
    )]);
    // An entity crosses to another resource as that resource's object for it.
    world.start(&[(
        "valet",
        &script(
            r#"
        local car = Resource.Import('garage').Car()
        assert(car == Vehicle.Get(car.Id) and car.Kind == 'vehicle')
        print('crossed ' .. car.Id)
        "#,
        ),
    )]);
    let car = world.server.shared.vehicles()[0];
    assert_eq!(world.printed(), [format!("crossed {}", car.get())]);
}

/// `SetRotation` stores pitch, roll and heading, each brought into -180 to 180; `SetHeading`
/// keeps the pitch and roll; the simulator is told to take up the rotation alone.
#[test]
fn entities_are_turned_whole_and_the_heading_alone_keeps_the_rest() {
    let mut world = World::new();
    world.start(&[(
        "turner",
        &script(
            r#"
        local crate = Object.Create('prop_box', Vector3(10.0, 20.0, 1.0))
        assert(crate:SetRotation(Vector3(90.0, 0.0, 30.0)))
        local turned = crate:GetRotation()
        assert(near(turned.x, 90) and near(turned.y, 0) and near(turned.z, 30))
        assert(near(crate:GetHeading(), turned.z))
        assert(crate:SetHeading(45) and near(crate:GetRotation().x, 90) and near(crate:GetRotation().z, 45))
        assert(crate:SetRotation({ x = 270.0, y = -190.0, z = 180.0 }))
        local wrapped = crate:GetRotation()
        assert(near(wrapped.x, -90) and near(wrapped.y, 170) and near(wrapped.z, -180))
        fails('must be finite numbers of degrees', crate.SetRotation, crate, Vector3(0 / 0, 0, 0))
        fails('must be finite numbers of degrees', crate.SetRotation, crate, Vector3(0, math.huge, 0))
        fails('must be a Vector3', crate.SetRotation, crate, 90)
        assert(crate:SetRotation(Vector3(90.0, 0.0, 0.0)))
        local gone = Object.Create('prop_box', Vector3(0.0, 0.0, 1.0))
        gone:Delete()
        local ok, why = gone:SetRotation(Vector3(1, 2, 3))
        assert(ok == false and why == 'gone' and gone:GetRotation() == nil)
        print(crate.Id)
        "#,
        ),
    )]);
    let printed = world.printed();
    let id = romevi_session::entity::EntityId::new(printed[0].parse().unwrap()).unwrap();
    let (generation, take, view) = world
        .server
        .shared
        .with_entity(id, |entity| {
            (entity.generation, entity.take, entity.packed())
        })
        .unwrap();
    assert!(generation > 1, "each change is a new generation");
    // No game has simulated it yet: the first to do so takes all of it up, rotation included.
    assert_eq!(take, romevi_session::entity::Take::ALL);
    // Its view carries the rotation, so a game that comes later lays it flat too.
    let rotation = view.body.unpack().unwrap().rotation;
    assert!((rotation[0] - 90.0).abs() < 0.01 && rotation[1].abs() < 0.01);
}

#[test]
fn peds_keep_health_weapons_groups_seats_and_orders() {
    let mut world = World::new();
    world.start(&[(
        "guards",
        &script(
            r#"
        local guard = Ped.Create('s_m_x_aa_airlineattendant_00', Vector3(10.0, 20.0, 1.0), 45.0)
        assert(guard.Kind == 'ped' and Ped.Get(guard.Id) == guard and Entity.Get(guard.Id) == guard)
        assert(tostring(guard) == 'Ped ' .. guard.Id and near(guard:GetHeading(), 45))
        assert(guard:GetHealth() == 200 and guard:GetMaxHealth() == 200)
        assert(guard:SetMaxHealth(300) and guard:GetMaxHealth() == 300)
        assert(guard:SetHealth(250) and guard:GetHealth() == 250)
        fails('must be from 1 to 1000', guard.SetMaxHealth, guard, 5000)
        assert(guard:GetArmour() == 0 and guard:SetArmour(40) and guard:GetArmour() == 40)
        fails('must be from 0 to 100', guard.SetArmour, guard, 150)
        assert(guard:GetWeapon() == nil)
        assert(guard:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'))
        assert(guard:GetWeapon() == Hash.Of('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'))
        assert(guard:GiveWeapon(Hash.Of('WEAPONSPEC_RIFLE')) and guard:GetWeapon() == Hash.Of('WEAPONSPEC_RIFLE'))
        assert(guard:RemoveWeapon() and guard:GetWeapon() == nil)
        fails("a weapon's name or its hash", guard.GiveWeapon, guard, {})
        assert(not guard:IsInvincible() and guard:SetInvincible(true) and guard:IsInvincible())
        assert(not guard:IsFrozen() and guard:SetFrozen(true) and guard:IsFrozen())
        assert(guard:SetFrozen(false) and not guard:IsFrozen())
        assert(not guard:IsDead())

        assert(guard:GetGroup() == nil)
        local guards = RelationshipGroup.Create('GUARDS')
        assert(guard:SetGroup(guards) and guard:GetGroup() == guards)
        assert(guard:SetGroup('THIEVES') and guard:GetGroup().Name == 'THIEVES')
        -- One of the game's own groups, by its hash.
        assert(guard:SetGroup(0x5678) and guard:GetGroup().Hash == 0x5678 and guard:GetGroup().Name == '')
        fails('the group of other players', guard.SetGroup, guard, Hash.Of('romevi_other_players'))

        -- Orders: one task at a time, numbered.
        assert(guard:GetTask() == nil)
        assert(guard:GoTo(Vector3(15.0, 20.0, 1.0), 2))
        local task, number, ended = guard:GetTask()
        assert(task == 'goTo' and number == 1 and ended == false)
        assert(guard:Wander() and guard:GetTask() == 'wander')
        assert(guard:StandStill() and guard:GetTask() == 'stand')
        assert(guard:Attack(3) and guard:GetTask() == 'combat')
        fails('a ped does not fight itself', guard.Attack, guard, guard)
        fails('must be a Player or a Ped', guard.Attack, guard, Vehicle.Create(0x99, Vector3(0, 0, 0)))
        local car = Vehicle.Create(0x99, Vector3(10.0, 25.0, 1.0))
        assert(guard:Follow(car, 3) and guard:GetTask() == 'follow')
        assert(guard:Follow(car.Id) and guard:FollowAtOffset(car, Vector3(1.0, 2.0, 0.0), 2))
        fails('must be a Player, a Ped or a Vehicle', guard.Follow, guard, {})
        assert(guard:PlayAnimation('amb@world', 'idle', { duration = 2000, flags = 1, aiFlags = 1 }))
        assert(guard:GetTask() == 'animation')
        fails("Did you mean 'flags'?", guard.PlayAnimation, guard, 'amb@world', 'idle', { flag = 1 })
        fails('1 to 128 bytes', guard.PlayAnimation, guard, '', 'idle')
        assert(guard:PlayAnimation(string.rep('d', 120), string.rep('c', 108)))
        fails('1 to 128 bytes', guard.PlayAnimation, guard, string.rep('d', 129), 'idle')
        assert(guard:ClearTask() and guard:GetTask() == 'stand')
        assert(select(2, guard:GetTask()) == 10)

        -- Seats.
        assert(guard:GetVehicle() == nil and guard:GetSeat() == nil)
        assert(guard:EnterVehicle(car))
        assert(car:GetOccupant(-1) == guard and guard:GetVehicle() == car and guard:GetSeat() == -1)
        assert(guard:LeaveVehicle() == true and car:GetOccupant(-1) == nil)
        assert(guard:LeaveVehicle() == false, 'in no vehicle')
        local driver = Ped.CreateInVehicle('s_m_x_aa_airlineattendant_00', car, 0)
        assert(car:GetOccupant(0) == driver and driver:GetSeat() == 0)
        fails('seat 0 is taken', Ped.CreateInVehicle, 0x1234, car, 0)
        local ok, why = guard:PutInVehicle(car, 0)
        assert(ok == false and why == 'taken')
        assert(guard:PutInVehicle(car.Id, 1) and guard:GetSeat() == 1)
        local ok2, why2 = guard:EnterVehicle(car, 0)
        assert(ok2 == false and why2 == 'taken')
        local all = Ped.All()
        assert(#all == 2 and all[1] == guard and all[2] == driver)
        assert(Ped.Get(car.Id) == nil and Vehicle.Get(guard.Id) == nil)

        -- Dead: it stays dead, and takes no orders.
        assert(driver:SetHealth(0) and driver:IsDead() and driver:GetHealth() == 0)
        local ok3, why3 = driver:SetHealth(100)
        assert(ok3 == false and why3 == 'dead')
        for _, order in ipairs({ 'StandStill', 'Wander', 'ClearTask', 'LeaveVehicle' }) do
            local ok4, why4 = driver[order](driver)
            assert(ok4 == false and why4 == 'dead', order)
        end
        local ok5, why5 = driver:GoTo(Vector3(0, 0, 0))
        assert(ok5 == false and why5 == 'dead')

        -- Gone.
        assert(guard:Delete())
        assert(guard:GetHealth() == nil and not guard:IsDead() and guard:GetTask() == nil)
        local ok6, why6 = guard:Wander()
        assert(ok6 == false and why6 == 'gone')
        local ok7, why7 = guard:SetArmour(1)
        assert(ok7 == false and why7 == 'gone')
        print('peds done')
        "#,
        ),
    )]);
    assert_eq!(world.printed(), ["peds done"]);
}

#[test]
fn objects_pickups_doors_and_relationship_groups() {
    let mut world = World::new();
    world.start(&[
        (
            "compound",
            &script(
                r#"
        local crate = Object.Create('prop_am_barrier_rope_01c', Vector3(1.0, 2.0, 3.0))
        assert(crate.Kind == 'object' and crate.Model == Hash.Model('prop_am_barrier_rope_01c'))
        assert(tostring(crate) == 'Object ' .. crate.Id and Object.Get(crate.Id) == crate)
        assert(not crate:IsFrozen() and crate:SetFrozen(true) and crate:IsFrozen())
        local pickup = Pickup.Create(0x77, Vector3(7.0, 8.0, 9.0), 30000)
        assert(pickup.Kind == 'pickup' and tostring(pickup) == 'Pickup ' .. pickup.Id)
        assert(Pickup.Get(pickup.Id) == pickup and Object.Get(pickup.Id) == pickup and Entity.Get(pickup.Id) == pickup)
        assert(Pickup.Get(crate.Id) == nil)
        assert(pickup:IsAvailable() and pickup:IsFrozen() and pickup:GetPosition() == Vector3(7.0, 8.0, 9.0))
        local objects, pickups = Object.All(), Pickup.All()
        assert(#objects == 2 and objects[1] == crate and objects[2] == pickup)
        assert(#pickups == 1 and pickups[1] == pickup)
        assert(Pickup.Create(0x77, Vector3(0, 0, 0)):Delete())
        fails('must be from 0 to', Pickup.Create, 0x77, Vector3(0, 0, 0), -1)

        -- Doors: this resource's names.
        assert(Door.Get('gate') == nil and #Door.All() == 0)
        local gate = Door.Add('gate', 0x66, Vector3(4.0, 5.0, 6.0))
        assert(Door.Get('gate') == gate and gate.Name == 'gate' and tostring(gate) == 'Door gate')
        assert(not gate:IsLocked() and gate:SetLocked(true) and gate:IsLocked())
        assert(Door.Add('gate', 0x66, Vector3(4.0, 5.0, 7.0)) == gate and not gate:IsLocked(), 'moved')
        -- Held open: a share of its way, whoever locks it; let go, nobody holds it.
        assert(gate:GetOpen() == nil and gate:SetOpen(true, { seconds = 4 }) and gate:GetOpen() == 1)
        assert(gate:SetOpen(-0.25) and gate:GetOpen() == -0.25)
        assert(gate:SetOpen(false, { seconds = 0 }) and gate:GetOpen() == 0)
        assert(not pcall(gate.SetOpen, gate, 1.5) and not pcall(gate.SetOpen, gate, 1, { seconds = 61 }))
        assert(not pcall(gate.SetOpen, gate, true, { speed = 1 }))
        assert(gate:SetOpen() and gate:GetOpen() == nil)
        local back = Door.Add('back', 0x66, Vector3(9.0, 5.0, 7.0))
        local doors = Door.All()
        assert(#doors == 2 and doors[1] == back and doors[2] == gate)
        assert(#Entity.All() == 2, 'a door is no entity')
        assert(back:Remove() and Door.Get('back') == nil and back:Remove() == false)
        assert(not back:IsLocked())
        local ok, why = back:SetLocked(true)
        assert(ok == false and why == 'gone')
        fails('1 to 64 bytes', Door.Add, '', 0x66, Vector3(0, 0, 0))

        -- Relationship groups.
        local guards = RelationshipGroup.Create('GUARDS')
        assert(guards.Name == 'GUARDS' and guards.Hash == Hash.Of('GUARDS'))
        assert(RelationshipGroup.Create('GUARDS') == guards and RelationshipGroup.Get('GUARDS') == guards)
        assert(RelationshipGroup.Get(guards.Hash) == guards and RelationshipGroup.Get('NOBODY') == nil)
        assert(tostring(guards) == 'RelationshipGroup GUARDS')
        local players = RelationshipGroup.Get('PLAYER')
        assert(players.Name == 'PLAYER' and RelationshipGroup.Create('PLAYER') == players)
        assert(guards:GetFeeling(players) == nil)
        assert(guards:SetFeeling(players, 'hate') and guards:GetFeeling('PLAYER') == 'hate')
        assert(players:GetFeeling(guards) == nil, 'one way')
        assert(guards:SetFeeling('PLAYER', 'companion') and guards:GetFeeling(players) == 'companion')
        assert(guards:ClearFeeling(players) == true and guards:ClearFeeling(players) == false)
        assert(guards:GetFeeling(players) == nil)
        fails("must be one of 'companion'", guards.SetFeeling, guards, players, 'love')
        fails('names no group', guards.SetFeeling, guards, 'NOBODY', 'hate')
        fails('letters, digits and underscores', RelationshipGroup.Create, 'two words')
        -- One of the game's own groups, by its hash: kept with no name.
        local gang = RelationshipGroup.Get(0x1234)
        assert(gang.Hash == 0x1234 and gang.Name == '' and RelationshipGroup.Get(0x1234) == gang)
        assert(tostring(gang) == 'RelationshipGroup 0x00001234')
        assert(guards:SetFeeling(0x1234, 'dislike') and guards:GetFeeling(gang) == 'dislike')
        assert(gang:SetFeeling(guards.Hash, 'hate') and gang:GetFeeling('GUARDS') == 'hate')
        -- The group of other players' stand-ins is the games' own.
        local others = Hash.Of('romevi_other_players')
        assert(RelationshipGroup.Get(others) == nil and RelationshipGroup.Get('romevi_other_players') == nil)
        fails('the group of other players', guards.SetFeeling, guards, others, 'hate')
        fails('the group of other players', RelationshipGroup.Create, 'romevi_other_players')
        print('compound done')
        "#,
            ),
        ),
        (
            "neighbour",
            &script(
                r#"
        -- Another resource's door of the same name is its own.
        local gate = Door.Add('gate', 0x66, Vector3(40.0, 5.0, 6.0))
        assert(gate:SetLocked(true) and #Door.All() == 1)
        local guards = RelationshipGroup.Get('GUARDS')
        assert(guards.Name == 'GUARDS', 'groups are the server\'s')
        -- A feeling another resource set is its own.
        local ok, why, holder = guards:SetFeeling(0x1234, 'like')
        assert(ok == false and why == 'held' and holder == 'compound', tostring(why))
        ok, why, holder = guards:ClearFeeling(0x1234)
        assert(ok == false and why == 'held' and holder == 'compound')
        assert(guards:GetFeeling(0x1234) == 'dislike')
        print('neighbour done')
        "#,
            ),
        ),
    ]);
    assert_eq!(world.printed(), ["compound done", "neighbour done"]);
}

/// Every hook, fired from the events the server hands the resources, with handlers that wait.
#[test]
fn entity_hooks_hear_the_server_and_hooks_that_ask_can_refuse() {
    let mut world = World::new();
    world.start(&[
        (
            "maker",
            r#"
        car = Vehicle.Create(0x99, Vector3(10.0, 20.0, 1.0))
        guard = Ped.Create(0x1234, Vector3(12.0, 20.0, 1.0))
        thief = Ped.Create(0x1234, Vector3(14.0, 20.0, 1.0))
        pickup = Pickup.Create(0x77, Vector3(7.0, 8.0, 9.0), 1000)
        "#,
        ),
        (
            "listener",
            r#"
        local function id(value) if value == nil then return 'nil' end return tostring(value.Id) end
        Entity.OnCreated(function(entity, creator)
            print(('created %s %s by %s'):format(entity.Kind, entity.Id, type(creator) == 'string' and creator or id(creator)))
        end)
        Entity.OnRemoved(function(entity, reason)
            Thread.Wait(10)
            print(('removed %s %s %s %s'):format(entity.Kind, entity.Id, reason, tostring(entity:Exists())))
        end)
        Entity.OnSimulatorChanged(function(entity, simulator, previous)
            print(('simulator %s %s %s'):format(entity.Id, id(simulator), id(previous)))
        end)
        Vehicle.OnProposed(function(player, proposal)
            print(('proposed %s %s %s %s'):format(player.Id, proposal.model, tostring(proposal.position), proposal.heading))
            return proposal.model ~= 1
        end)
        Vehicle.OnEntering(function(vehicle, player, seat)
            print(('entering %s %s %s'):format(vehicle.Id, player.Id, seat))
            return seat ~= -1
        end)
        Vehicle.OnEntering(function() Thread.Wait(5) return false end)
        Vehicle.OnEntered(function(vehicle, player, seat, fromSeat)
            print(('entered %s %s %s %s'):format(vehicle.Id, player.Id, seat, tostring(fromSeat)))
        end)
        Vehicle.OnLeft(function(vehicle, player, seat) print(('left %s %s %s'):format(vehicle.Id, player.Id, seat)) end)
        Vehicle.OnPedLeft(function(vehicle, ped, seat) print(('ped left %s %s %s'):format(vehicle.Id, ped.Id, seat)) end)
        Vehicle.OnDestroyed(function(vehicle) print('destroyed ' .. vehicle.Id .. ' ' .. tostring(vehicle:IsDestroyed())) end)
        Vehicle.OnPlateChanged(function(vehicle, plate, previous)
            print(('plate %s %s %s'):format(vehicle.Id, plate, tostring(previous)))
        end)
        Vehicle.OnConditionChanged(function(vehicle, condition, previous)
            print(('condition %s %s/%s/%s was %s'):format(vehicle.Id,
                table.concat(condition.doorsOff, ','), table.concat(condition.tyresBurst, ','),
                table.concat(condition.windowsGone, ','), #previous.doorsOff))
        end)
        Ped.OnDamaged(function(ped, hit)
            Thread.Wait(20)
            print(('damaged %s by %s %s %s %s %s %s %s %s'):format(ped.Id, id(hit.attacker), hit.weapon, hit.damage,
                hit.health, hit.armourDamage, hit.armour, hit.bone, hit.part))
        end)
        Ped.OnDied(function(ped, death)
            print(('died %s by %s %s %s %s'):format(ped.Id, death.killer and (death.killer.Kind or 'player') .. ' ' .. id(death.killer) or 'nil',
                death.weapon, death.bone, tostring(death.part)))
        end)
        Ped.OnTaskEnded(function(ped, task, number) print(('task %s %s %s'):format(ped.Id, task, number)) end)
        Pickup.OnPickingUp(function(pickup, player) return player.Id ~= 2 end)
        Pickup.OnCollected(function(pickup, player)
            Thread.Wait(0)
            print(('collected %s %s %s'):format(pickup.Id, player.Id, tostring(pickup:IsAvailable())))
        end)
        Pickup.OnRespawned(function(pickup) print('respawned ' .. pickup.Id) end)
        "#,
        ),
    ]);
    // Players are listed to running resources (the server does it every turn of its loop), so
    // after they start; a player in a hook is the connected Player of its id.
    world.runtime.set_players(&[player(1), player(2)]);
    let shared = std::sync::Arc::clone(&world.server.shared);
    let mut hooks = EntityHooks::default();
    let ids = |kind: Kind| shared.entities_of(kind);
    let car = ids(Kind::Vehicle)[0];
    let (guard, thief) = (ids(Kind::Ped)[0], ids(Kind::Ped)[1]);
    let pickup = ids(Kind::Object)[0];
    let n = |id: EntityId| u64::from(id.get());
    let event = |name: &str, body: serde_json::Value| Event::new(name, vec![body]).unwrap();
    let mut told = |world: &mut World, event: Event, source: u64| {
        hooks.told(&mut world.runtime, Some(&shared), &event, source);
        world.clean();
    };

    told(
        &mut world,
        crate::world::peds::created(car, Kind::Vehicle, 0x99, "maker")
            .unwrap()
            .1,
        0,
    );
    told(
        &mut world,
        crate::world::peds::created(pickup, Kind::Object, 0x77, "maker")
            .unwrap()
            .1,
        0,
    );
    told(
        &mut world,
        event(
            "romevi:entityCreated",
            json!({"entity": n(car), "kind": "vehicle", "model": 0x99, "creator": 1}),
        ),
        1,
    );
    told(
        &mut world,
        event(
            "romevi:entitySimulatorChanged",
            json!({"entity": n(guard), "simulator": 1, "previous": null, "generation": 1}),
        ),
        1,
    );
    told(
        &mut world,
        event(
            "romevi:enteredVehicle",
            json!({"vehicle": n(car), "seat": 0, "from": -1}),
        ),
        1,
    );
    told(
        &mut world,
        event("romevi:leftVehicle", json!({"vehicle": n(car), "seat": 0})),
        1,
    );
    told(
        &mut world,
        crate::world::peds::left_vehicle(guard, car, 1).unwrap().1,
        0,
    );
    shared.wreck_vehicle(car).unwrap();
    told(
        &mut world,
        event("romevi:vehicleDestroyed", json!({"vehicle": n(car)})),
        0,
    );
    told(
        &mut world,
        event(
            "romevi:vehicleConditionChanged",
            json!({
                "vehicle": n(car),
                "condition": {"doorsOff": [0, 3], "tyresBurst": [], "windowsGone": [11]},
                "previous": {"doorsOff": [], "tyresBurst": [], "windowsGone": []},
            }),
        ),
        0,
    );
    for (plate, previous) in [("12ABC345", json!(null)), ("ROME VI", json!("12ABC345"))] {
        told(
            &mut world,
            event(
                "romevi:vehiclePlateChanged",
                json!({"vehicle": n(car), "plate": plate, "previous": previous}),
            ),
            0,
        );
    }
    told(
        &mut world,
        event(
            "romevi:pedDamaged",
            json!({"ped": n(guard), "attacker": 1, "weapon": 7, "damage": 25.0, "health": 175.0,
                   "armourDamage": 15.0, "armour": 5.0, "bone": 31086, "part": "head"}),
        ),
        1,
    );
    told(
        &mut world,
        crate::world::peds::died_event(guard, Some(n(thief)), 7, 0)
            .unwrap()
            .1,
        0,
    );
    told(
        &mut world,
        crate::world::peds::died_event(thief, None, 0, 0).unwrap().1,
        0,
    );
    told(
        &mut world,
        event(
            "romevi:pedTaskEnded",
            json!({"ped": n(guard), "task": "goTo", "number": 3}),
        ),
        0,
    );
    told(
        &mut world,
        event(
            "romevi:pickupCollected",
            json!({"pickup": n(pickup), "model": 0x77}),
        ),
        1,
    );
    told(
        &mut world,
        crate::world::objects::respawned(pickup).unwrap().1,
        0,
    );
    // Gone, the entity still reads as what it was.
    assert!(shared.delete_entity(car));
    told(
        &mut world,
        event(
            "romevi:entityRemoved",
            json!({"entity": n(car), "reason": Removal::Deleted.name()}),
        ),
        0,
    );
    // A door is the Door class's: no entity hook hears of it.
    let door = shared.add_door("maker", 77, 0x66, [1.0, 2.0, 3.0]).unwrap();
    told(
        &mut world,
        crate::world::peds::created(door, Kind::Object, 0x66, "maker")
            .unwrap()
            .1,
        0,
    );
    // Handlers that wait go on at the ticks after.
    world.tick(0);
    world.tick(30);
    world.clean();
    let (car, guard, thief, pickup) = (n(car), n(guard), n(thief), n(pickup));
    assert_eq!(
        world.printed(),
        [
            format!("created vehicle {car} by maker"),
            format!("created pickup {pickup} by maker"),
            format!("created vehicle {car} by 1"),
            format!("simulator {guard} 1 nil"),
            format!("entered {car} 1 0 -1"),
            format!("left {car} 1 0"),
            format!("ped left {car} {guard} 1"),
            format!("destroyed {car} true"),
            format!("condition {car} 0,3//11 was 0"),
            format!("plate {car} 12ABC345 nil"),
            format!("plate {car} ROME VI 12ABC345"),
            format!("died {guard} by ped {thief} 7 0 nil"),
            format!("died {thief} by nil 0 0 nil"),
            format!("task {guard} goTo 3"),
            format!("respawned {pickup}"),
            format!("collected {pickup} 1 true"),
            format!("damaged {guard} by 1 7 25.0 175.0 15.0 5.0 31086 head"),
            format!("removed vehicle {car} deleted false"),
        ]
    );

    // Hooks that ask: a refusal is enough, a handler that waits has allowed.
    let car = ids(Kind::Vehicle);
    assert!(car.is_empty());
    let car = shared
        .create_vehicle(
            "maker",
            0x99,
            &romevi_session::entity::Body::at([0.0, 0.0, 1.0], 0.0),
        )
        .unwrap();
    let pickup = EntityId::new(pickup).unwrap();
    let seat = |seat| crate::world::vehicles::Pending::Seat {
        player: PlayerId::new(1),
        connection: 1,
        entity: car,
        seat,
    };
    for (number, allowed) in [(-1, false), (0, true)] {
        assert_eq!(
            hooks.asked(&mut world.runtime, Some(&shared), &seat(number).event(), 1),
            allowed
        );
    }
    let proposal = |model| crate::world::vehicles::Pending::Propose {
        player: PlayerId::new(1),
        connection: 1,
        reference: 1,
        model,
        body: romevi_session::entity::Body::at([1.0, 2.0, 3.0], 90.0),
        seat: -1,
    };
    assert!(!hooks.asked(&mut world.runtime, Some(&shared), &proposal(1).event(), 1));
    assert!(hooks.asked(
        &mut world.runtime,
        Some(&shared),
        &proposal(0x99).event(),
        1
    ));
    let take = |player| crate::world::vehicles::Pending::Pickup {
        player: PlayerId::new(player),
        connection: 1,
        entity: pickup,
        model: 0x77,
    };
    assert!(hooks.asked(&mut world.runtime, Some(&shared), &take(1).event(), 1));
    assert!(!hooks.asked(&mut world.runtime, Some(&shared), &take(2).event(), 2));
    world.clean();
    let car = n(car);
    assert_eq!(
        world.printed(),
        [
            format!("entering {car} 1 -1"),
            format!("entering {car} 1 0"),
            "proposed 1 1 Vector3(1.0, 2.0, 3.0) 90.0".to_owned(),
            "proposed 1 153 Vector3(1.0, 2.0, 3.0) 90.0".to_owned(),
        ]
    );
    // Handlers that stopped listening are not asked; the hook allows.
    world.runtime.stop("listener").unwrap();
    assert!(hooks.asked(&mut world.runtime, Some(&shared), &seat(-1).event(), 1));
}

/// A handler is taken off with `handler:Remove()`; without the server, entities raise.
#[test]
fn entity_handlers_come_off_and_entities_need_the_server() {
    let mut world = World::new();
    world.start(&[(
        "once",
        r#"
        local handler
        handler = Vehicle.OnDestroyed(function(vehicle)
            print('destroyed ' .. vehicle.Id)
            assert(handler:Remove() and not handler:Remove())
        end)
        car = Vehicle.Create(0x99, Vector3(0.0, 0.0, 1.0))
        "#,
    )]);
    let shared = std::sync::Arc::clone(&world.server.shared);
    let car = shared.vehicles()[0];
    let mut hooks = EntityHooks::default();
    let destroyed = Event::new(
        "romevi:vehicleDestroyed",
        vec![json!({"vehicle": u64::from(car.get())})],
    )
    .unwrap();
    for _ in 0..2 {
        hooks.told(&mut world.runtime, Some(&shared), &destroyed, 0);
    }
    world.clean();
    assert_eq!(world.printed(), [format!("destroyed {}", car.get())]);

    let mut bare = Runtime::new();
    let files = std::collections::BTreeMap::from([
        (
            "manifest.toml".to_owned(),
            b"scripts = ['main.lua']".to_vec(),
        ),
        (
            "main.lua".to_owned(),
            br#"
            local ok, why = pcall(Vehicle.Create, 0x99, Vector3(0, 0, 0))
            assert(not ok and why:find('entities need the server', 1, true), why)
            print('bare done')
            "#
            .to_vec(),
        ),
    ]);
    let bundle = romevi_session::resource::cache::CachedResource {
        info: romevi_session::resource::ResourceInfo {
            name: "bare".into(),
            version_hash: romevi_session::resource::cache::version_hash(&files),
        },
        files,
    };
    bare.start(&bundle).unwrap();
    assert!(bare.errors.is_empty(), "{:?}", bare.errors);
}
