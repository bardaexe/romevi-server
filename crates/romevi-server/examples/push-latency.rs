//! How long something the server sends takes to reach a player's game: a local server with one
//! resource whose page callback `ping`, called by one client (the sender), sends a page message
//! to another (the probe) with `Nui.Send`. The probe runs as the game's session thread does
//! (motion every 50 ms, the push stream in between); each message is timed from the moment the
//! sender starts sending its `ping` to the moment the probe has it, so it includes the sender's
//! own trip to the server.
//!
//! `cargo run --release -p romevi-server --example push-latency -- [count] [datagrams]`
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use romevi_server::{Server, ServerOptions};
use romevi_session::packet::{ToClient, ToServer};
use romevi_session::{Connection, Pushed, Transform};

/// The game's motion rate (`romevi-client` session.rs).
const SYNC_EVERY: Duration = Duration::from_millis(50);

fn main() {
    let mut arguments = std::env::args().skip(1);
    let count: usize = arguments.next().and_then(|n| n.parse().ok()).unwrap_or(40);
    let datagrams = arguments.next().as_deref() == Some("datagrams");

    // One folder for every run: the server keeps its database open until the process ends, so
    // each run clears what the last one left.
    let root = std::env::temp_dir().join("romevi-push-latency");
    let _ = std::fs::remove_dir_all(&root);
    let resource = root.join("pingpong");
    std::fs::create_dir_all(resource.join("ui")).unwrap();
    std::fs::write(
        resource.join("manifest.lua"),
        "scripts { 'server.lua' }\nui_page 'ui/index.html'\n",
    )
    .unwrap();
    std::fs::write(resource.join("ui/index.html"), "<!DOCTYPE html>\n").unwrap();
    std::fs::write(
        resource.join("server.lua"),
        "Nui.OnCallback('ping', function(_, data) Nui.Send(Player.Get(data.target), data.n) end)\n",
    )
    .unwrap();
    let server = Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 2,
        key: String::new(),
    })
    .unwrap();
    server
        .set_resource_list(
            root.clone(),
            root.join("framework.sqlite"),
            vec!["pingpong".into()],
        )
        .unwrap();
    if datagrams {
        server
            .set_datagrams("127.0.0.1:0".parse().unwrap())
            .unwrap();
    }
    let address = server.local_addr().unwrap();
    std::thread::spawn(move || server.run());

    let mut connection = Connection::join(address, "probe", "").unwrap();
    if datagrams {
        connection.enable_datagrams().unwrap();
    }
    let snapshot = connection.snapshot().unwrap();
    let epoch = snapshot.world_epoch;
    connection.report_loaded(epoch).unwrap();
    let probe = connection.player_id.get();
    let listener = connection.listen().unwrap();

    // The sender: one ping at a time, at moments unrelated to the probe's motion rate.
    let sent: Arc<Mutex<Option<(u64, Instant)>>> = Arc::default();
    {
        let sent = Arc::clone(&sent);
        let mut sender = Connection::join(address, "sender", "").unwrap();
        std::thread::spawn(move || {
            let mut number = 0u64;
            loop {
                std::thread::sleep(Duration::from_millis(40 + (number * 37) % 61));
                if sent.lock().unwrap().is_some() {
                    continue;
                }
                number += 1;
                let ping = ToServer::NuiCallback {
                    resource: "pingpong".into(),
                    name: "ping".into(),
                    id: number,
                    body: serde_json::json!({ "target": probe, "n": number }),
                };
                *sent.lock().unwrap() = Some((number, Instant::now()));
                sender.push(&ping).unwrap();
            }
        });
    }

    let mut times = Vec::new();
    let mut sequence = 0u32;
    while times.len() < count {
        let started = Instant::now();
        sequence += 1;
        connection
            .synchronize(
                epoch,
                sequence,
                Some(Transform::new([0.0, 0.0, 0.0], 0.0).unwrap()),
            )
            .unwrap();
        let next = started + SYNC_EVERY;
        while let Some(pushed) = listener.wait(next.saturating_duration_since(Instant::now())) {
            let now = Instant::now();
            let Pushed::Packets(packets) = pushed else {
                continue;
            };
            for packet in &packets {
                let mut sent = sent.lock().unwrap();
                if let (Some((expected, at)), ToClient::NuiMessage { data, .. }) = (*sent, packet)
                    && data.as_u64() == Some(expected)
                {
                    times.push(now - at);
                    *sent = None;
                }
            }
        }
    }
    report(&mut times, if datagrams { "datagrams" } else { "tcp" });
}

fn report(times: &mut [Duration], mode: &str) {
    times.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let mean = times.iter().map(|d| ms(*d)).sum::<f64>() / times.len() as f64;
    println!(
        "{mode}: {} answers; min {:.1} ms, median {:.1} ms, mean {:.1} ms, p95 {:.1} ms, max {:.1} ms",
        times.len(),
        ms(times[0]),
        ms(times[times.len() / 2]),
        mean,
        ms(times[times.len() * 95 / 100]),
        ms(times[times.len() - 1])
    );
}
