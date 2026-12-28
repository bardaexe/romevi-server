// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! `PersonalVehicle` from scripts, on a server with one player whose account is `ada`.

use std::time::{Duration, Instant};

use romevi_session::entity::EntityId;
use romevi_session::{Motion, Player, PlayerId, Transform};
use serde_json::{Value, json};

use crate::app::{Hub, Seat, SeatLink};
use crate::resources::host::Host;
use crate::resources::tests::{Fixture, player, seen};
use crate::world::{Moment, vehicles::Pending};

const ADA: PlayerId = PlayerId::new(1);
const BOB: PlayerId = PlayerId::new(2);
/// Where both stand.
const HERE: [f32; 3] = [10.0, 10.0, 0.0];

fn enter(shared: &Hub, id: PlayerId, account: Option<&str>) {
    shared.world(|world| {
        world.players.insert(
            id,
            Player {
                id,
                name: format!("p{}", id.get()),
                motion: Some(Motion {
                    sequence: 1,
                    transform: Some(Transform::new(HERE, 0.0).unwrap()),
                }),
            },
        );
        let now = Instant::now();
        let mut seat = Seat::new(SeatLink::new("token".into(), None), id.get(), now);
        seat.loaded = Some(world.world_epoch);
        seat.heard = Some(now);
        seat.account = account.map(str::to_owned);
        world.seats.insert(id, seat);
    });
}

struct Garage {
    server: crate::Server,
    host: Host,
    _fixture: Fixture,
    began: Instant,
    now: Instant,
}

impl Garage {
    fn new(scripts: &[(&str, &str)]) -> Self {
        let fixture = Fixture::new();
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        enter(&server.shared, ADA, Some("account:ada"));
        enter(&server.shared, BOB, None);
        for (name, script) in scripts {
            fixture.resource(name, "scripts = ['server.lua']", script);
        }
        let mut host = Host::with_world(
            fixture.0.clone(),
            fixture.0.join("framework.sqlite"),
            scripts.iter().map(|(name, _)| (*name).to_owned()).collect(),
            Some(std::sync::Arc::downgrade(&server.shared)),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        let mut ada = player(1);
        ada.account = Some("ada".into());
        host.players(vec![ada, player(2)]);
        let began = Instant::now();
        Self {
            server,
            host,
            _fixture: fixture,
            began,
            now: began,
        }
    }

    /// Runs the command `line`, a second of the server, and gives what the scripts reported.
    fn run(&mut self, line: &str) -> Vec<Vec<Value>> {
        self.host.console(line).unwrap();
        self.second()
    }

    fn second(&mut self) -> Vec<Vec<Value>> {
        self.host.outgoing();
        self.now += Duration::from_secs(1);
        self.host
            .runtime
            .tick(self.now - self.began, Duration::from_millis(100));
        self.server.shared.personal_vehicles_maintain(self.now);
        self.host.outgoing();
        let errors = &self.host.runtime.errors;
        assert!(errors.is_empty(), "{errors:?}");
        seen(&mut self.host)
    }

    fn car(&self) -> EntityId {
        self.server.shared.vehicles()[0]
    }

    fn may_sit(&self, player: PlayerId) -> bool {
        let seat = Pending::Seat {
            player,
            connection: player.get(),
            entity: self.car(),
            seat: 0,
        };
        let moment = Moment {
            requires_spawn: false,
            ..self.server.shared.moment()
        };
        let (asked, _) = self.server.shared.world(|world| world.ask(seat, moment));
        asked.is_some()
    }
}

/// Reports every hook that only tells.
const HOOKS: &str = r#"
    for _, name in ipairs({ 'OnAdded', 'OnChanged', 'OnCalled', 'OnStored', 'OnDestroyed' }) do
        PersonalVehicle[name](function(personal, a, b)
            seen(name, personal.Id, type(a) == 'string' and a or nil, b)
        end)
    end
    PersonalVehicle.OnRemoved(function(personal, info, reason)
        seen('OnRemoved', personal.Id, reason, info.plate, info.data.price)
    end)
"#;

#[test]
fn a_vehicle_is_given_called_put_away_and_comes_back_as_it_was() {
    let script = format!(
        "{HOOKS}{}",
        r#"
        local car
        Command.Register('give', function()
            local ada = Player.Get(1)
            car = PersonalVehicle.Add(ada, {
                model = 0x1234, name = 'Van', plate = 'rome 6', parts = { parts = { 7, 9 } }, data = { price = 5 },
            })
            assert(PersonalVehicle.Is(car) and car.Model == 0x1234 and car:Exists() and car:IsPersisted())
            assert(car:GetOwner() == ada and car:GetAccount() == 'ada')
            assert(car:GetPlate() == 'ROME 6' and car:GetName() == 'Van' and car:GetData('price') == 5)
            assert(not car:IsOut() and car:GetVehicle() == nil and car:GetPosition() == nil)
            assert(PersonalVehicle.Get(car.Id) == car and PersonalVehicle.GetOf('ada')[1] == car)
            assert(#PersonalVehicle.All() == 1 and #PersonalVehicle.GetOf(Player.Get(2)) == 0)
        end)
        Command.Register('call', function()
            local vehicle, why = car:Call():Await()
            seen('called', vehicle ~= nil, why)
        end)
        Command.Register('use', function()
            local vehicle = car:GetVehicle()
            assert(car:IsOut() and PersonalVehicle.FromVehicle(vehicle) == car)
            assert(vehicle:GetPlate() == 'ROME 6' and #vehicle:GetParts().parts == 2)
            vehicle:SetEngineHealth(400.0)
            vehicle:SetFuel(0.35)
            vehicle:SetCondition({ doorsOff = { 1 } })
        end)
        Command.Register('store', function() assert(car:Store() and not car:IsOut()) end)
        Command.Register('look', function()
            local state = car:GetState()
            local vehicle = car:GetVehicle()
            seen(state.engineHealth, math.floor(state.fuel * 100 + 0.5), state.doorsOff[1],
                vehicle and vehicle:GetEngineHealth(), vehicle and vehicle:GetCondition().doorsOff[1])
        end)
        Command.Register('sell', function() assert(car:Remove() and not car:Exists() and car:GetInfo() == nil) end)
        "#
    );
    let mut garage = Garage::new(&[("garage", &script)]);
    assert_eq!(
        garage.run("give"),
        [vec![json!("OnAdded"), json!(1), json!(null), json!(null)]]
    );
    let called = garage.run("call");
    assert!(
        called.contains(&vec![json!("called"), json!(true), json!(null)]),
        "{called:?}"
    );
    assert!(
        called
            .iter()
            .any(|one| one[0] == "OnCalled" && one[3] == "call"),
        "{called:?}"
    );
    garage.run("use");
    let stored = garage.run("store");
    assert_eq!(
        stored,
        [vec![
            json!("OnStored"),
            json!(1),
            json!("stored"),
            json!(null)
        ]]
    );
    assert!(garage.server.shared.vehicles().is_empty());
    let held = garage.run("look");
    assert_eq!(
        held,
        [vec![
            json!(400.0),
            json!(35),
            json!(1),
            json!(null),
            json!(null)
        ]]
    );
    garage.run("call");
    let back = garage.run("look");
    assert_eq!(
        back,
        [vec![
            json!(400.0),
            json!(35),
            json!(1),
            json!(400.0),
            json!(1)
        ]]
    );
    // One that stands elsewhere is brought: it stays the same vehicle.
    let car = garage.car();
    garage
        .server
        .shared
        .place_entity(car, [500.0, 500.0, 0.0])
        .unwrap();
    garage.run("call");
    let at = garage
        .server
        .shared
        .with_entity(car, |entity| entity.position());
    assert!(at.is_some_and(|at| (at[0] - 14.0).abs() < 0.1), "{at:?}");
    let sold = garage.run("sell");
    assert_eq!(
        sold,
        [vec![
            json!("OnRemoved"),
            json!(1),
            json!("removed"),
            json!("ROME 6"),
            json!(5)
        ]]
    );
    assert!(garage.server.shared.vehicles().is_empty());
}

#[test]
fn any_resource_refuses_a_call_and_a_wreck_waits_for_its_repair() {
    let script = format!(
        "{HOOKS}{}",
        r#"
        local car = PersonalVehicle.Add('ada', { model = 0x1234 })
        Command.Register('call', function()
            local vehicle, why = car:Call():Await()
            seen('called', vehicle ~= nil, why)
        end)
        Command.Register('spawn', function() assert(car:Spawn(Vector4(1.0, 2.0, 3.0, 90.0))) end)
        Command.Register('wreck', function() car:GetVehicle():Destroy() end)
        Command.Register('repair', function() assert(car:Repair()) end)
        "#
    );
    let refuser = "local no = true \
        PersonalVehicle.OnCalling(function(personal, how) assert(how == 'call') if no then return false end end) \
        Command.Register('allow', function() no = false end)";
    let mut garage = Garage::new(&[("garage", &script), ("rules", refuser)]);
    let called = |garage: &mut Garage| {
        let mut said = garage.run("call");
        said.retain(|one| one[0] == "called");
        said
    };
    assert_eq!(
        called(&mut garage),
        [vec![json!("called"), json!(false), json!("refused")]]
    );
    garage.run("spawn");
    let wrecked = garage.run("wreck");
    assert_eq!(
        wrecked,
        [vec![
            json!("OnDestroyed"),
            json!(1),
            json!(null),
            json!(null)
        ]]
    );
    garage.run("allow");
    assert_eq!(
        called(&mut garage),
        [vec![json!("called"), json!(false), json!("destroyed")]]
    );
    garage.run("repair");
    assert_eq!(
        called(&mut garage),
        [vec![json!("called"), json!(true), json!(null)]]
    );
}

#[test]
fn the_server_turns_away_whom_the_owner_does_not_let_in() {
    let script = r#"
        local car = PersonalVehicle.Add('ada', { model = 0x1234 })
        car:Spawn(Vector3(10.0, 10.0, 0.0))
        Command.Register('owner', function() assert(car:SetAccess('owner') and car:GetAccess() == 'owner') end)
        Command.Register('both', function()
            assert(car:SetAccess({ Player.Get(2) }) and car:GetAccess()[1] == Player.Get(2))
        end)
        Command.Register('all', function() assert(car:SetAccess('everyone')) end)
    "#;
    let mut garage = Garage::new(&[("garage", script)]);
    assert!(garage.may_sit(ADA) && garage.may_sit(BOB));
    garage.run("owner");
    assert!(garage.may_sit(ADA) && !garage.may_sit(BOB));
    garage.run("both");
    assert!(garage.may_sit(BOB));
    garage.run("owner");
    garage.run("all");
    assert!(garage.may_sit(BOB));
}

#[test]
fn a_vehicle_goes_in_when_its_owner_leaves_and_a_passing_one_goes_for_good() {
    let script = format!(
        "{HOOKS}{}",
        r#"
        local kept = PersonalVehicle.Add(Player.Get(1) or 'ada', { model = 0x1234, data = { price = 1 } })
        assert(kept:Spawn(Vector3(10.0, 10.0, 0.0)))
        Command.Register('own', function()
            local found = Vehicle.Create(0x99, Vector3(20.0, 10.0, 0.0))
            local mine = PersonalVehicle.AddFrom(Player.Get(2), found, { data = { price = 2 } })
            assert(mine:IsOut() and mine:GetVehicle() == found and not mine:IsPersisted())
            local again, why = PersonalVehicle.AddFrom('ada', found)
            assert(again == nil and why == 'taken')
        end)
        "#
    );
    let mut garage = Garage::new(&[("garage", &script)]);
    garage.run("own");
    garage.server.shared.world(|world| world.seats.clear());
    let said: Vec<Vec<Value>> = (0..3).flat_map(|_| garage.second()).collect();
    let has = |what: Value| said.iter().any(|one| json!(one) == what);
    assert!(has(json!(["OnStored", 1, "owner-left", null])), "{said:?}");
    assert!(
        has(json!(["OnRemoved", 2, "owner-left", null, 2])),
        "{said:?}"
    );
    assert_eq!(garage.server.shared.personal_list(None), [1]);
    assert!(garage.server.shared.vehicles().is_empty());
}

#[test]
fn mistakes_are_errors() {
    let script = r#"
        local function wrong(says, fn, ...)
            local ok, why = pcall(fn, ...)
            assert(not ok and why:find(says, 1, true), why)
        end
        wrong('owner', PersonalVehicle.Add, 5, { model = 1 })
        wrong('model', PersonalVehicle.Add, 'ada', {})
        wrong("Did you mean 'plate'?", PersonalVehicle.Add, 'ada', { model = 1, plat = 'A' })
        wrong('1 to 8', PersonalVehicle.Add, 'ada', { model = 1, plate = 'TOO LONG 1' })
        wrong('state.fuel', PersonalVehicle.Add, 'ada', { model = 1, state = { fuel = 2 } })
        local car = PersonalVehicle.Add('ada', { model = 1 })
        wrong('everyone', car.SetAccess, car, 'nobody')
        wrong('16384', car.SetData, car, 'big', ('x'):rep(20000))
        assert(car:SetData('small', { 1, 2 }) and car:GetAllData().small[2] == 2)
        assert(car:SetData('small', nil) and next(car:GetAllData()) == nil)
        assert(car:SetState({ dirt = 0.5 }) and car:GetState().dirt == 0.5 and car:GetState().bodyHealth == 1000)
        assert(car:SetOwner('bob') and car:GetAccount() == 'bob')
        assert(PersonalVehicle.Get(99) == nil and PersonalVehicle.Get(-1) == nil)
    "#;
    Garage::new(&[("garage", script)]).second();
}
