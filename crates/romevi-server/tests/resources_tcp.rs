//! Two headless clients against a real server on a loopback socket. The server runs in this
//! process: the program itself refuses to start without a portal license.

use romevi_server::{Server, ServerOptions};
use romevi_session::{
    Connection, Listener, Pushed,
    resource::{Event, cache::Cache},
};
use std::{
    io::{BufReader, Write},
    net::SocketAddr,
    path::PathBuf,
    time::{Duration, Instant},
};

struct Fixture {
    root: PathBuf,
    address: SocketAddr,
    console: std::io::PipeWriter,
}
impl Fixture {
    fn start() -> Self {
        let root =
            std::env::temp_dir().join(format!("romevi-resources-tcp-{}", std::process::id()));
        std::fs::create_dir_all(root.join("chat")).unwrap();
        std::fs::write(
            root.join("chat/manifest.lua"),
            "server_script 'server.lua'; client_script 'client.lua'; file 'large.txt'; legacy_client_scripts 'yes'",
        )
        .unwrap();
        std::fs::write(root.join("chat/server.lua"),"RegisterNetEvent('chat:send',function(text) TriggerClientEvent('chat:message',-1,source,text) end)").unwrap();
        std::fs::write(
            root.join("chat/client.lua"),
            "RegisterNetEvent('chat:message',function() end)",
        )
        .unwrap();
        std::fs::write(root.join("chat/large.txt"), "chunk\n".repeat(4000)).unwrap();
        let server = Server::bind(ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        server.set_world(&root.join("world.sqlite"), None).unwrap();
        server
            .set_resource_list(
                root.clone(),
                root.join("framework.sqlite"),
                vec!["chat".into()],
            )
            .unwrap();
        let (input, console) = std::io::pipe().unwrap();
        server.resource_console_from(BufReader::new(input)).unwrap();
        let address = server.local_addr().unwrap();
        // The server thread ends with the test process.
        std::thread::spawn(move || server.run());
        Self {
            root,
            address,
            console,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The events `listener` is pushed up to and including the first named `name`.
fn heard_until(listener: &Listener, name: &str) -> Vec<Event> {
    let until = Instant::now() + Duration::from_secs(3);
    let mut heard = Vec::new();
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match listener.wait(left) {
            Some(Pushed::Events(events)) => {
                let done = events.iter().any(|event| event.name == name);
                heard.extend(events);
                if done {
                    return heard;
                }
            }
            Some(Pushed::Packets(_)) => {}
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => panic!("{name} never arrived"),
        }
    }
}

// phase 6: delete with the old API (client scripts and their events go as a whole; a page's
// download, cache and reload are `nui_tcp`'s)
#[test]
fn two_headless_clients_download_cache_reload_and_exchange_script_events() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let mut b = Connection::join(fixture.address, "bob", "").unwrap();
    let cache = Cache::new(&fixture.root.join("cache"), &fixture.address.to_string()).unwrap();
    let bundles = cache.sync(&mut a).unwrap();
    assert_eq!(bundles.len(), 1);
    assert!(!bundles[0].files.contains_key("server.lua"));
    assert_eq!(
        bundles[0].files["large.txt"],
        "chunk\n".repeat(4000).as_bytes()
    );
    let old = bundles[0].info.version_hash.clone();
    assert_eq!(cache.sync(&mut a).unwrap()[0].info.version_hash, old);
    // Each stream opens with the world's clock.
    let (heard_a, heard_b) = (a.listen().unwrap(), b.listen().unwrap());
    heard_until(&heard_a, "romevi:world");
    heard_until(&heard_b, "romevi:world");
    b.send_event(&Event::new("chat:send", vec![serde_json::json!("hello from bob")]).unwrap())
        .unwrap();
    assert!(
        heard_until(&heard_a, "chat:message")
            .iter()
            .any(|e| e.name == "chat:message" && e.args[1] == "hello from bob")
    );
    heard_until(&heard_b, "chat:message");
    // Once only.
    assert!(!matches!(
        heard_a.wait(Duration::from_millis(200)),
        Some(Pushed::Events(events)) if events.iter().any(|event| event.name == "chat:message")
    ));
    std::fs::write(
        fixture.root.join("chat/client.lua"),
        "RegisterNetEvent('chat:message',function(text) assert(text) end)",
    )
    .unwrap();
    fixture.console.write_all(b"refresh\n").unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while a.resources().unwrap()[0].version_hash == old {
        assert!(Instant::now() < until);
    }
    let changed = cache.sync(&mut a).unwrap();
    assert_ne!(changed[0].info.version_hash, old);
    assert!(String::from_utf8_lossy(&changed[0].files["client.lua"]).contains("assert(text)"));
    drop(a);
    drop(b);
}
