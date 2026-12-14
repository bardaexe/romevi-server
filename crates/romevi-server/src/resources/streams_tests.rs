//! The streams of the scripting API together (docs/design/SCRIPT-API.md, 8.3.2): one resource on
//! the new API only that uses players (3a), entities (3b), buckets and storage (3c) and the web
//! (3d) at once, in the test host on a real server with a game joined over loopback TCP.
use super::buckets::tests::{Folder, join, listed, serve, tick};
use super::host::Host;
use romevi_session::{entity::Kind, resource::Event};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

/// A web server on loopback that answers every request with `seen <path>`.
fn web() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut received = Vec::new();
                let mut chunk = [0u8; 1024];
                while !received.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => received.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&received);
                let path = head.split(' ').nth(1).unwrap_or_default();
                let body = format!("seen {path}");
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    base
}

#[test]
fn one_resource_uses_players_entities_buckets_storage_and_the_web_together() {
    let server = serve();
    let _game = join(&server, "ana");
    let folder = Folder::new();
    folder.resource(
        "arena",
        r#"
        local base
        Event.On('arena:base', function(url) base = url end)
        -- The ped that will hurt and kill the player, in the default world.
        Ped.Create(0x1234, Vector3(12.0, 20.0, 1.0))

        Player.OnSpawned(function(player)
            assert(player:SetArmour(50))
            assert(player:GiveWeapon('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'))
            assert(player:SetBucket(3))
            local bucket = player:GetBucket()
            local car = Vehicle.Create(0x99, Vector3(10.0, 20.0, 1.0))
            assert(car:SetBucket(bucket))
            Storage.Set('spawned', {
                armour = player:GetArmour(),
                weapon = player:GetWeapon() == Hash.Of('WEAPONSPEC_PISTOL_SERVICE_DEFAULT'),
                bucket = bucket.Id,
                same = bucket == Bucket.Get(3),
                car = car:GetBucket().Id,
                players = #bucket:GetPlayers(),
                carId = car.Id,
            })
        end)

        Player.OnDamaged(function(player, hit)
            Storage.Set('hit', { kind = hit.attacker.Kind, ped = Ped.Get(hit.attacker.Id) == hit.attacker,
                part = hit.part })
        end)

        World.OnExplosion(function(blast)
            Storage.Set('blast', { vehicle = tostring(blast.vehicle),
                same = blast.vehicle == Vehicle.Get(blast.vehicle.Id) })
        end)

        Player.OnDied(function(player, death)
            local killer = death.killer
            local kills = (Storage.Get('kills') or 0) + 1
            Storage.Set('kills', kills)
            local answer = Http.Get(('%s/died/%s/%d'):format(base, death.part, kills)):Await()
            Storage.Set('died', {
                part = death.part,
                killer = tostring(killer),
                ped = killer == Ped.Get(killer.Id),
                status = answer.status,
                body = answer.body,
                kills = Storage.Get('kills'),
            })
        end)
        "#,
    );
    let mut host = Host::with_world(
        folder.0.clone(),
        folder.database(),
        vec!["arena".into()],
        Some(Arc::downgrade(&server.shared)),
    )
    .unwrap();
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    listed(&server, &mut host);
    let player = server
        .shared
        .lobby
        .lock()
        .unwrap()
        .players
        .keys()
        .next()
        .unwrap()
        .get();
    host.runtime.fire("event arena:base", &[json!(web())]);
    let ped = u64::from(server.shared.entities_of(Kind::Ped)[0].get());
    let event = |name: &str, body: Value| Event::new(name, vec![body]).unwrap();

    // Spawned: armour, a weapon, bucket 3 and a car there.
    host.lifecycle(&event("romevi:playerSpawned", json!({})), player);
    tick(&mut host, 10);
    let spawned: Value = serde_json::from_str(&folder.kept("arena", "spawned").unwrap()).unwrap();
    let car = spawned["carId"].as_u64().unwrap();
    assert_eq!(
        spawned,
        json!({"armour": 50, "weapon": true, "bucket": 3, "same": true, "car": 3, "players": 1,
               "carId": car})
    );

    // Hurt by the ped, a car exploding, then killed by the ped.
    host.lifecycle(
        &event(
            "romevi:playerDamaged",
            json!({"attacker": ped, "weapon": 7, "damage": 50.0, "health": 150.0,
                   "bone": 31086, "part": "head"}),
        ),
        player,
    );
    host.lifecycle(
        &event(
            "romevi:explosion",
            json!({"type": 7, "x": 10.0, "y": 20.0, "z": 1.0, "scale": 1.0, "owner": null,
                   "weapon": 0, "projectile": false, "vehicle": car}),
        ),
        0,
    );
    host.lifecycle(
        &event(
            "romevi:playerDied",
            json!({"killer": ped, "weapon": 7, "bone": 31086, "part": "head"}),
        ),
        player,
    );
    let until = Instant::now() + Duration::from_secs(10);
    let mut now = 10;
    while folder.kept("arena", "died").is_none() && Instant::now() < until {
        now += 10;
        tick(&mut host, now);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(host.runtime.errors.is_empty(), "{:?}", host.runtime.errors);
    let kept =
        |key: &str| -> Value { serde_json::from_str(&folder.kept("arena", key).unwrap()).unwrap() };
    assert_eq!(
        kept("hit"),
        json!({"kind": "ped", "ped": true, "part": "head"})
    );
    assert_eq!(
        kept("blast"),
        json!({"vehicle": format!("Vehicle {car}"), "same": true})
    );
    assert_eq!(
        kept("died"),
        json!({"part": "head", "killer": format!("Ped {ped}"), "ped": true, "status": 200,
               "body": "seen /died/head/1", "kills": 1})
    );
    assert_eq!(folder.kept("arena", "kills").as_deref(), Some("1"));
    host.stop_all();
}
