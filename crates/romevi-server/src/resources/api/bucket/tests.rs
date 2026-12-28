// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The `Bucket` class as resources use it: real resources in the test host on a real server, with
//! a game joined over loopback (QUIC); and `Bucket.OnClosed` through the server's own resource worker.
use crate::resources::host::Host;
use crate::{Server, ServerOptions};
use romevi_link::Connection;
use romevi_session::Transform;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

pub(in crate::resources) struct Folder(pub(in crate::resources) PathBuf);

impl Folder {
    pub(in crate::resources) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-buckets-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    pub(in crate::resources) fn resource(&self, name: &str, script: &str) {
        let folder = self.0.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.toml"), "scripts = ['main.lua']").unwrap();
        std::fs::write(folder.join("main.lua"), script).unwrap();
    }

    pub(in crate::resources) fn database(&self) -> PathBuf {
        self.0.join("framework.sqlite")
    }

    /// What resource `owner` keeps under `key` (`Storage`), as text.
    pub(in crate::resources) fn kept(&self, owner: &str, key: &str) -> Option<String> {
        use rusqlite::OptionalExtension;
        rusqlite::Connection::open(self.database())
            .ok()?
            .query_row(
                "SELECT value FROM resource_kvp WHERE resource=?1 AND key=?2",
                [owner, key],
                |row| row.get(0),
            )
            .optional()
            .ok()?
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A server on loopback (QUIC) with a world (weather 7).
pub(in crate::resources) fn serve() -> Server {
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    server
        .set_world(std::path::Path::new(":memory:"), Some(7))
        .unwrap();
    server.serve_in_background();
    server
}

/// A game in the server's world.
pub(in crate::resources) fn join(server: &Server, name: &str) -> Connection {
    let mut connection = Connection::join(server.local_addr().unwrap(), name, "").unwrap();
    connection.report_loaded(0).unwrap();
    let pose = Transform::new([0.0, 0.0, 0.0], 0.0).unwrap();
    connection.synchronize_with(0, 1, Some(pose), &[]).unwrap();
    connection
}

/// Tell the resources who is here, as the server's resource worker does every turn.
pub(in crate::resources) fn listed(server: &Server, host: &mut Host) {
    let hub = &server.shared;
    let mut list = crate::resources::exchange::PlayerList::default();
    let players = hub
        .world(|lobby| list.changed(hub, lobby))
        .map(crate::resources::exchange::Listed::together)
        .expect("a list never made is made");
    host.players(players);
}

pub(in crate::resources) fn tick(host: &mut Host, ms: u64) {
    host.runtime
        .tick(Duration::from_millis(ms), Duration::from_millis(100));
}

#[test]
fn a_bucket_is_its_number_and_keeps_its_own_world() {
    let server = serve();
    let _game = join(&server, "ana");
    let folder = Folder::new();
    folder.resource(
        "rooms",
        r#"
        local function fails(pattern, fn, ...)
            local ok, why = pcall(fn, ...)
            assert(not ok, 'expected a failure: ' .. pattern)
            assert(tostring(why):find(pattern), tostring(why))
            assert(tostring(why):find('main.lua:%d+:'), 'at the script line: ' .. tostring(why))
        end

        -- One object per number, open or not.
        local zero, five = Bucket.Get(0), Bucket.Get(5)
        assert(zero == Bucket.Get(0) and five == Bucket.Get(5.0) and zero ~= five)
        assert(Bucket.Get(five) == five, 'a bucket gives itself')
        assert(zero.Id == 0 and five.Id == 5 and math.type(five.Id) == 'integer')
        assert(tostring(five) == 'Bucket 5')
        assert(Bucket.Get(4294967295).Id == 4294967295)
        local rooms = { [five] = 'five' }
        assert(rooms[Bucket.Get(5)] == 'five')
        fails('Bucket.Get: argument 1 %(bucket%) is a number from 0 to 4294967295, not %-1', Bucket.Get, -1)
        fails('Bucket.Get: argument 1 %(bucket%) is a number from 0 to 4294967295', Bucket.Get, 4294967296)
        fails('Bucket.Get: argument 1 %(bucket%) must be a Bucket', Bucket.Get, 'five')
        fails('Bucket.Get: argument 1 %(bucket%) must be a Bucket', Bucket.Get, 1.5)
        fails("Bucket has no 'id'. Did you mean 'Id'%?", function() return five.id end)
        fails('Bucket.Id cannot be changed', function() five.Id = 3 end)
        fails('call it on a bucket, with a colon: bucket:Close', Bucket.Get(5).Close)
        fails('Json.Encode: a Bucket is not JSON', Json.Encode, five)

        -- Bucket 0 is the default world: always open, the server's sky, never closed.
        assert(zero:IsOpen() and not five:IsOpen())
        assert(zero:GetWeather() == 7, "the server's weather")
        local hour, minute = zero:GetTime()
        assert(math.type(hour) == 'integer' and hour >= 0 and hour <= 23 and minute >= 0 and minute <= 59)
        assert(not zero:IsTimeFrozen() and zero:GetTimeSpeed() == 30)
        -- Its sky is the server's unless the owner lets resources set it.
        assert(Server.GetSetting('resources_set_weather_time', false) == false)
        local refused = ": bucket 0's weather and time are the server's here: resources_set_weather_time = true"
        fails('bucket:SetWeather' .. refused, zero.SetWeather, zero, 'CLEAR')
        fails('bucket:SetTime' .. refused, zero.SetTime, zero, 12, 0)
        fails('bucket:SetTimeFrozen' .. refused, zero.SetTimeFrozen, zero, true)
        fails('bucket:SetTimeSpeed' .. refused, zero.SetTimeSpeed, zero, 2)
        fails('bucket:Close: not on bucket 0', zero.Close, zero)
        assert(zero:GetWeather() == 7 and not zero:IsTimeFrozen(), 'refusals change nothing')
        assert(not five:IsOpen(), 'refusals open nothing')

        -- Weather, by name or by hash.
        assert(five:SetWeather('CLEAR') == true)
        assert(five:IsOpen(), 'a setting opens it')
        assert(five:GetWeather() == Hash.Of('CLEAR'))
        assert(five:SetWeather(-1) and five:GetWeather() == 4294967295)
        assert(five:SetWeather(Hash.Of('RAIN')) and five:GetWeather() == Hash.Of('RAIN'))
        -- Over a while: the bucket's weather is the new one at once, its games blend to it.
        assert(five:SetWeather('CLEAR', 30) and five:GetWeather() == Hash.Of('CLEAR'))
        assert(five:SetWeather('RAIN', 0.5))
        fails('bucket:SetWeather: argument 2 %(seconds%) is 0 to 600', five.SetWeather, five, 'RAIN', 601)
        fails('bucket:SetWeather: argument 2 %(seconds%) is 0 to 600', five.SetWeather, five, 'RAIN', -1)
        fails('bucket:SetWeather: argument 2 %(seconds%) must be a number', five.SetWeather, five, 'RAIN', 'slow')
        assert(zero:GetWeather() == 7, 'bucket 0 keeps the server\'s')
        fails('bucket:SetWeather: argument 1 %(weather%) must not be empty', five.SetWeather, five, '')
        fails('bucket:SetWeather: argument 1 %(weather%) is a name or a 32%-bit hash', five.SetWeather, five, 4294967296)
        fails('bucket:SetWeather: argument 1 %(weather%) must be a whole number', five.SetWeather, five, true)

        -- Time, and a frozen clock.
        assert(five:SetTime(13, 45) == true)
        assert(five:SetTimeFrozen(true) == true)
        hour, minute = five:GetTime()
        assert(hour == 13 and minute == 45, hour .. ':' .. minute)
        assert(five:SetTime(6, 0) and select(1, five:GetTime()) == 6, 'set while frozen, it stays there')
        assert(five:SetTimeFrozen(false) == true)
        fails('bucket:SetTime: argument 1 %(hour%) is 0 to 23, not 24', five.SetTime, five, 24, 0)
        fails('bucket:SetTime: argument 2 %(minute%) is 0 to 59, not 60', five.SetTime, five, 1, 60)
        fails('bucket:SetTime: argument 2 %(minute%) must be a whole number', five.SetTime, five, 1)
        fails('bucket:SetTimeFrozen: argument 1 %(frozen%) must be a boolean', five.SetTimeFrozen, five, 'yes')
        -- How fast its clock runs: 30 until set; a frozen clock stays frozen at another speed.
        assert(five:GetTimeSpeed() == 30 and not five:IsTimeFrozen())
        assert(five:SetTimeSpeed(1440) == true and five:GetTimeSpeed() == 1440)
        assert(five:SetTimeFrozen(true) and five:SetTimeSpeed(1) and five:IsTimeFrozen())
        assert(five:GetTimeSpeed() == 1 and five:SetTimeFrozen(false) and not five:IsTimeFrozen())
        fails('bucket:SetTimeSpeed: argument 1 %(speed%) is above 0, not 0: use bucket:SetTimeFrozen', five.SetTimeSpeed, five, 0)
        fails('bucket:SetTimeSpeed: argument 1 %(speed%) is above 0 and at most 1440, not %-1', five.SetTimeSpeed, five, -1)
        fails('bucket:SetTimeSpeed: argument 1 %(speed%) is above 0 and at most 1440, not 1441', five.SetTimeSpeed, five, 1441)
        fails('bucket:SetTimeSpeed: argument 1 %(speed%) must be a number', five.SetTimeSpeed, five, 'fast')

        -- Population and lockdown, on any bucket.
        assert(five:SetPopulationEnabled(false) == true)
        assert(zero:SetPopulationEnabled(true) == true)
        fails('bucket:SetPopulationEnabled: argument 1 %(enabled%) must be a boolean', five.SetPopulationEnabled, five, 1)
        for _, mode in ipairs({ 'inactive', 'relaxed', 'strict' }) do
            assert(Bucket.Get(6):SetEntityLockdown(mode) == true)
        end
        fails("bucket:SetEntityLockdown: argument 1 %(mode%) is 'inactive', 'relaxed' or 'strict', not 'off'",
            five.SetEntityLockdown, five, 'off')

        -- The open buckets, 0 first.
        local all = Bucket.All()
        assert(#all == 3 and all[1] == zero and all[2] == five and all[3] == Bucket.Get(6))

        -- Players, once the resources are told who is here: the one game is in bucket 0.
        assert(#zero:GetPlayers() == 0, 'a game the resources are not told of yet is left out')
        Event.On('rooms:listed', function()
            local everyone = zero:GetPlayers()
            assert(#everyone == 1, #everyone)
            assert(#five:GetPlayers() == 0)
            local player = everyone[1]
            assert(player == Player.Get(player.Id), 'the Player object')
            player:SetBucket(5)
            assert(#zero:GetPlayers() == 0 and five:GetPlayers()[1] == player)

            -- Closing: its players back in 0, its settings forgotten, the object the same.
            assert(five:Close() == true)
            assert(not five:IsOpen() and Bucket.Get(5) == five)
            assert(#zero:GetPlayers() == 1 and #five:GetPlayers() == 0)
            assert(player:GetBucket() == zero)
            assert(five:GetWeather() == 7, 'a closed bucket would start with bucket 0\'s sky')
            assert(five:Close() == false, 'it was not open')
            assert(#Bucket.All() == 2)

            -- A bucket crosses to another resource as that resource's object.
            Event.Emit('rooms:bucket', Bucket.Get(6))
            Storage.Set('done', true)
        end)

        -- The owner turned `resources_set_weather_time` on: bucket 0's sky is set as any bucket's.
        Event.On('rooms:allowed', function()
            assert(Server.GetSetting('resources_set_weather_time', false) == true)
            assert(zero:SetWeather('RAIN') == true and zero:GetWeather() == Hash.Of('RAIN'))
            assert(zero:SetTimeFrozen(true) == true and zero:IsTimeFrozen())
            assert(zero:SetTime(18, 30) == true)
            local hour, minute = zero:GetTime()
            assert(hour == 18 and minute == 30, hour .. ':' .. minute)
            assert(zero:SetTimeSpeed(1) == true and zero:GetTimeSpeed() == 1)
            fails('bucket:Close: not on bucket 0', zero.Close, zero)
            Storage.Set('allowed', true)
        end)
        "#,
    );
    folder.resource(
        "guest",
        r#"
        Event.On('rooms:bucket', function(bucket)
            assert(bucket == Bucket.Get(6) and tostring(bucket) == 'Bucket 6')
            Storage.Set('heard', bucket.Id)
        end)
        "#,
    );
    let mut host = Host::with_world(
        folder.0.clone(),
        folder.database(),
        vec!["guest".into(), "rooms".into()],
        Some(Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    listed(&server, &mut host);
    host.runtime.fire("event rooms:listed", &[]);
    tick(&mut host, 10);
    tick(&mut host, 20);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(folder.kept("rooms", "done").as_deref(), Some("true"));
    assert_eq!(folder.kept("guest", "heard").as_deref(), Some("6"));
    // The owner turns `resources_set_weather_time` on, then off: bucket 0 is the server's again.
    let owner = |value: &str| {
        server
            .shared
            .convars
            .write()
            .unwrap()
            .insert("resources_set_weather_time".into(), value.into());
    };
    owner("on");
    host.runtime.fire("event rooms:allowed", &[]);
    tick(&mut host, 10);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(folder.kept("rooms", "allowed").as_deref(), Some("true"));
    let main = server.shared.bucket_sky(0);
    assert!(main.frozen && main.speed == 1.0 && main.weather != 7);
    owner("off");
    server.shared.follow_main_sky();
    let main = server.shared.bucket_sky(0);
    assert!(!main.frozen && main.speed == 30.0 && main.weather == 7);
    host.stop_all();
}

#[test]
fn a_closed_bucket_tells_the_resources_and_handlers_may_wait() {
    let server = serve();
    let folder = Folder::new();
    folder.resource(
        "closer",
        r#"
        Database.Execute('CREATE TABLE IF NOT EXISTS closer_log (bucket INTEGER)')
        Bucket.OnClosed(function(bucket)
            assert(bucket == Bucket.Get(9), tostring(bucket))
            Thread.Wait(20)
            local promise = Promise.New()
            Timer.After(10, function() promise:Resolve(bucket.Id) end)
            local id = promise:Await()
            local row = Database.Insert('INSERT INTO closer_log VALUES (?)', { id })
            Storage.Set('closed', { bucket = id, open = bucket:IsOpen(), row = row })
        end)
        local removed = Bucket.OnClosed(function() Storage.Set('removed ran', true) end)
        assert(removed:Remove())
        assert(Bucket.Get(9):SetWeather('RAIN'))
        -- Closed once the worker runs, so the server's event reaches the resources.
        Timer.After(50, function() assert(Bucket.Get(9):Close()) end)
        "#,
    );
    server
        .set_resource_list(folder.0.clone(), folder.database(), vec!["closer".into()])
        .unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while folder.kept("closer", "closed").is_none() && Instant::now() < until {
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        folder.kept("closer", "closed").as_deref(),
        Some(r#"{"bucket":9,"open":false,"row":1}"#)
    );
    assert_eq!(folder.kept("closer", "removed ran"), None);
    assert!(
        server
            .shared
            .resources
            .get()
            .unwrap()
            .shutdown(Duration::from_secs(5))
    );
}

#[test]
fn players_and_entities_move_between_buckets_as_objects() {
    let server = serve();
    let _game = join(&server, "ana");
    let folder = Folder::new();
    folder.resource(
        "movers",
        r#"
        local function fails(pattern, fn, ...)
            local ok, why = pcall(fn, ...)
            assert(not ok, 'expected a failure: ' .. pattern)
            assert(tostring(why):find(pattern), tostring(why))
        end
        local kept, car
        Event.On('movers:go', function()
            -- A player: player:GetBucket gives the Bucket; SetBucket takes one or its number.
            local player = Player.All()[1]
            kept = player
            assert(player:GetBucket() == Bucket.Get(0), tostring(player:GetBucket()))
            assert(player:SetBucket(Bucket.Get(4)) == true)
            assert(player:GetBucket() == Bucket.Get(4) and Bucket.Get(4):IsOpen())
            assert(Bucket.Get(4):GetPlayers()[1] == player and #Bucket.Get(0):GetPlayers() == 0)
            assert(player:SetBucket(0) == true and player:GetBucket().Id == 0)
            fails('player:SetBucket: argument 1 %(bucket%) is a number from 0 to 4294967295, not %-1',
                player.SetBucket, player, -1)
            fails('player:SetBucket: argument 1 %(bucket%) must be a Bucket', player.SetBucket, player, 'four')

            -- An entity: the same, through the entity's own primitives.
            car = Vehicle.Create(0x99, Vector3(10.0, 20.0, 1.0))
            assert(car:GetBucket() == Bucket.Get(0))
            assert(car:SetBucket(Bucket.Get(4)) == true)
            assert(car:GetBucket() == Bucket.Get(4))
            assert(car:SetBucket(7) == true and car:GetBucket() == Bucket.Get(7))
            fails('entity:SetBucket: argument 1 %(bucket%) is a number from 0 to 4294967295',
                car.SetBucket, car, 4294967296)
            assert(car:Delete())
            local ok, why = car:SetBucket(1)
            assert(not ok and why == 'gone' and car:GetBucket() == nil)
            Storage.Set('moved', true)
        end)
        -- After the player left: their object finds nothing.
        Event.On('movers:after', function()
            assert(kept:GetBucket() == nil)
            local ok, why = kept:SetBucket(2)
            assert(not ok and why == 'gone')
            Storage.Set('after', true)
        end)
        "#,
    );
    let mut host = Host::with_world(
        folder.0.clone(),
        folder.database(),
        vec!["movers".into()],
        Some(Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    listed(&server, &mut host);
    host.runtime.fire("event movers:go", &[]);
    tick(&mut host, 10);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(folder.kept("movers", "moved").as_deref(), Some("true"));
    host.players(Vec::new());
    host.runtime.fire("event movers:after", &[]);
    tick(&mut host, 20);
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    assert_eq!(folder.kept("movers", "after").as_deref(), Some("true"));
    host.stop_all();
}
