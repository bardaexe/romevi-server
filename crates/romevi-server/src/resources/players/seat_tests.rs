//! `player:GetVehicle`, `GetSeat`, `PutInVehicle` and `LeaveVehicle`, as resources use them: a
//! real game on loopback TCP is in the server's world, and a resource seats it in shared
//! vehicles and takes it out again.
use super::super::{players, storage};
use romevi_script::{Outbound, Runtime, ScriptPlayer, Side};
use romevi_session::{Connection, Pushed};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A server that takes games on loopback TCP, and a folder for one resource.
struct World {
    root: PathBuf,
    server: crate::Server,
    runtime: Runtime,
}

impl World {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-player-seats-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        let listener = server.listener.try_clone().unwrap();
        let serving = Arc::clone(&server.shared);
        std::thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                let shared = Arc::clone(&serving);
                std::thread::spawn(move || {
                    let _ = shared.serve(socket);
                });
            }
        });
        let world = Some(Arc::downgrade(&server.shared));
        let mut runtime = Runtime::new(Side::Server);
        storage::install(
            &mut runtime,
            storage::open(&root.join("framework.sqlite")).unwrap(),
            world.clone(),
        );
        players::install(&mut runtime, players::Players::default(), world);
        Self {
            root,
            server,
            runtime,
        }
    }

    /// A game that joined and is in the server's world.
    fn join(&self, name: &str) -> Connection {
        let mut connection = Connection::join(self.server.local_addr().unwrap(), name, "").unwrap();
        connection.report_loaded(0).unwrap();
        connection
    }

    fn start(&mut self, script: &str) {
        let folder = self.root.join("seats");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.lua"), "server_script 'server.lua'").unwrap();
        std::fs::write(folder.join("server.lua"), script).unwrap();
        let loaded = super::super::catalog::load_selected(&self.root, &["seats".to_owned()]);
        self.runtime
            .start(&loaded.bundles[0].scripts, None)
            .unwrap();
        self.clean();
    }

    fn clean(&self) {
        assert!(self.runtime.errors.is_empty(), "{:#?}", self.runtime.errors);
    }

    /// Run a console line, let its handler finish, and give what the resource printed.
    fn run(&mut self, line: &str) -> Vec<String> {
        self.runtime.command(0, line, true).unwrap();
        self.runtime
            .tick(Duration::from_millis(1), Duration::from_millis(100));
        self.clean();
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

fn listed(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([0.0, 0.0, 0.0]),
        admin: false,
        account: None,
        dead: Some(false),
        health: Some(200.0),
    }
}

/// The next `romevi:seatOrder` a game's push stream brings: its first argument.
fn seat_order(stream: &romevi_session::Listener) -> serde_json::Value {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Some(Pushed::Events(events)) = stream.wait(Duration::from_millis(100))
            && let Some(event) = events
                .into_iter()
                .find(|event| event.name == "romevi:seatOrder")
        {
            return event.args[0].clone();
        }
    }
    panic!("no seat order came");
}

const SCRIPT: &str = r#"
local function fails(pattern, fn, ...)
    local ok, why = pcall(fn, ...)
    assert(not ok, 'expected an error like ' .. pattern)
    assert(tostring(why):find(pattern, 1, true), tostring(why))
end

local car = Vehicle.Create('airbus', Vector3(5.0, 0.0, 0.0))

Command.Register('seat', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    assert(player, 'the game is listed')
    -- In nothing yet.
    assert(player:GetVehicle() == nil and player:GetSeat() == nil)
    assert(player:LeaveVehicle() == false)
    -- The driver's seat when none is named.
    assert(player:PutInVehicle(car) == true)
    assert(player:GetVehicle() == car and player:GetSeat() == -1)
    assert(car:GetOccupant(-1) == player)
    print('driving')
end)

Command.Register('move', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    -- By the vehicle's id, to another seat: the driver's is free again.
    assert(player:PutInVehicle(car.Id, 2) == true)
    assert(player:GetSeat() == 2 and car:GetOccupant(-1) == nil and car:GetOccupant(2) == player)
    -- Mistakes raise; the world's no is a reason.
    fails('must be from -1 (the driver) to 15', player.PutInVehicle, player, car, 16)
    fails('Vehicle', player.PutInVehicle, player, 'airbus')
    fails('call it on a player, with a colon', Player.Get(tonumber(args[1])).GetVehicle)
    local elsewhere = Vehicle.Create('airbus', Vector3(9.0, 0.0, 0.0))
    assert(elsewhere:SetBucket(3))
    local ok, why = player:PutInVehicle(elsewhere)
    assert(ok == false and why == 'bucket', tostring(why))
    assert(elsewhere:Delete())
    ok, why = player:PutInVehicle(elsewhere)
    assert(ok == false and why == 'gone', tostring(why))
    ok, why = player:PutInVehicle(2000000)
    assert(ok == false and why == 'gone', tostring(why))
    assert(player:GetSeat() == 2, 'still where they were')
    -- Listed, but not in the server's world.
    ok, why = Player.Get(99):PutInVehicle(car)
    assert(ok == false and why == 'not-spawned', tostring(why))
    assert(Player.Get(99):GetVehicle() == nil and Player.Get(99):LeaveVehicle() == false)
    print('moved')
end)

Command.Register('out', function(_, args)
    local player = Player.Get(tonumber(args[1]))
    assert(player:LeaveVehicle() == true)
    assert(player:GetVehicle() == nil and player:GetSeat() == nil)
    assert(car:GetOccupant(2) == nil)
    assert(player:LeaveVehicle() == false)
    print('out')
end)
"#;

#[test]
fn a_resource_seats_a_player_and_takes_them_out() {
    let mut world = World::new();
    let game = world.join("ana");
    let stream = game.listen().unwrap();
    let id = game.player_id.get();
    world.start(SCRIPT);
    world.runtime.set_players(&[listed(id), listed(99)]);

    assert_eq!(world.run(&format!("seat {id}")), ["driving"]);
    // Their game is ordered into the seat, as the server already has them.
    let car = world.server.shared.vehicles()[0];
    let order = seat_order(&stream);
    assert_eq!(
        (order["entity"].as_u64(), order["seat"].as_i64()),
        (Some(u64::from(car.get())), Some(-1))
    );
    assert_eq!(
        world.server.shared.vehicle_of(game.player_id),
        Some((car, -1))
    );

    assert_eq!(world.run(&format!("move {id}")), ["moved"]);
    assert_eq!(seat_order(&stream)["seat"].as_i64(), Some(2));

    assert_eq!(world.run(&format!("out {id}")), ["out"]);
    assert!(seat_order(&stream)["seat"].is_null());
    assert_eq!(world.server.shared.vehicle_of(game.player_id), None);
}

#[test]
fn without_the_server_s_world_a_player_sits_in_nothing() {
    let root = std::env::temp_dir().join(format!(
        "romevi-player-seats-bare-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let folder = root.join("bare");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("manifest.lua"), "server_script 'server.lua'").unwrap();
    std::fs::write(
        folder.join("server.lua"),
        r#"
        Command.Register('try', function()
            local player = Player.Get(1)
            assert(player:GetVehicle() == nil and player:GetSeat() == nil)
            local ok, why = pcall(player.PutInVehicle, player, 1048577)
            assert(not ok and tostring(why):find('this server has no shared vehicles', 1, true), tostring(why))
            ok, why = pcall(player.LeaveVehicle, player)
            assert(not ok and tostring(why):find('this server has no shared vehicles', 1, true), tostring(why))
            print('none')
        end)
        "#,
    )
    .unwrap();
    let mut runtime = Runtime::new(Side::Server);
    players::install(&mut runtime, players::Players::default(), None);
    let loaded = super::super::catalog::load_selected(&root, &["bare".to_owned()]);
    runtime.start(&loaded.bundles[0].scripts, None).unwrap();
    runtime.set_players(&[listed(1)]);
    runtime.command(0, "try", true).unwrap();
    runtime.tick(Duration::from_millis(1), Duration::from_millis(100));
    assert!(runtime.errors.is_empty(), "{:#?}", runtime.errors);
    let printed: Vec<String> = runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(printed, ["none"]);
    let _ = std::fs::remove_dir_all(&root);
}
