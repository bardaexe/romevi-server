// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A headless client against a real server on a loopback socket: a resource's page (NUI) is
//! downloaded on the files stream and cached by hash, the server talks to it and it calls the
//! server back.

use romevi_link::nui_cache::UiCache;
use romevi_link::{Connection, Listener};
use romevi_server::{Server, ServerOptions};
use romevi_session::{
    Error, Pushed,
    packet::{ToClient, ToServer},
};
use serde_json::json;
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

/// Bytes no text transfer would survive, longer than two chunks.
fn image() -> Vec<u8> {
    (0..700_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect()
}

impl Fixture {
    fn start() -> Self {
        let root = std::env::temp_dir().join(format!("romevi-nui-network-{}", std::process::id()));
        let hud = root.join("[ui]/hud");
        std::fs::create_dir_all(hud.join("ui/assets/Fonts Folder")).unwrap();
        std::fs::write(
            hud.join("manifest.toml"),
            "scripts = ['server.lua']\nui_page = 'ui/index.html'\nfiles = ['ui/index.html', 'ui/**/*.png', 'ui/assets/**']",
        )
        .unwrap();
        std::fs::write(
            hud.join("server.lua"),
            r#"
            Nui.OnCallback('ready', function(player, data)
                Nui.Send(player, { action = 'open', echo = data.hello })
                Nui.SetFocus(player, true, true)
                return { ok = true, player = player.Id }
            end)
            Command.Register('announce', function(_, args)
                Nui.SendAll({ action = 'announce', text = args[1] })
            end, { restricted = true })
            "#,
        )
        .unwrap();
        std::fs::write(hud.join("ui/index.html"), "<html><body>hud</body></html>").unwrap();
        std::fs::write(hud.join("ui/logo.png"), image()).unwrap();
        std::fs::write(
            hud.join("ui/assets/Fonts Folder/Big Font.woff2"),
            [0u8, 1, 2, 255],
        )
        .unwrap();
        // Never sent: not named by `files`.
        std::fs::write(hud.join("ui/notes.md"), "private").unwrap();
        // Another page: its callback waits a tick before it answers.
        let shop = root.join("shop");
        std::fs::create_dir_all(shop.join("ui")).unwrap();
        std::fs::write(
            shop.join("manifest.toml"),
            "scripts = ['server.lua']\nui_page = 'ui/index.html'\nfiles = ['ui/index.html']",
        )
        .unwrap();
        std::fs::write(
            shop.join("server.lua"),
            r#"
            Nui.OnCallback('ready', function(player, data)
                Nui.Send(player, { action = 'open', echo = data.hello })
                Nui.SetFocus(player, true, true)
                Thread.Wait(0)
                return { ok = true, player = player.Id }
            end)
            "#,
        )
        .unwrap();
        std::fs::write(shop.join("ui/index.html"), "<html><body>shop</body></html>").unwrap();
        std::fs::create_dir_all(root.join("plain")).unwrap();
        std::fs::write(root.join("plain/manifest.toml"), "scripts = ['server.lua']").unwrap();
        std::fs::write(root.join("plain/server.lua"), "").unwrap();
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
                vec!["hud".into(), "plain".into(), "shop".into()],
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

/// What the server pushes next: the first packets within 5 s, and any right behind them.
fn packets(listener: &Listener) -> Vec<ToClient> {
    let until = Instant::now() + Duration::from_secs(5);
    let mut taken = Vec::new();
    while taken.is_empty() {
        let left = until.saturating_duration_since(Instant::now());
        match listener.wait(left) {
            Some(Pushed::Packets(packets)) => taken.extend(not_orders(packets)),
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
            None => panic!("no packet arrived"),
        }
    }
    while let Some(pushed) = listener.wait(Duration::from_millis(50)) {
        match pushed {
            Pushed::Packets(packets) => taken.extend(not_orders(packets)),
            Pushed::Closed(error) => panic!("the push stream ended: {error}"),
        }
    }
    taken
}

/// Whether no packet is pushed for a moment.
fn no_packets(listener: &Listener) -> bool {
    loop {
        match listener.wait(Duration::from_millis(200)) {
            None => return true,
            // The server's orders (its world's clock among them) come on their own.
            Some(Pushed::Packets(packets))
                if packets
                    .iter()
                    .all(|packet| matches!(packet, ToClient::Order(_))) => {}
            Some(Pushed::Packets(_)) => return false,
            Some(Pushed::Closed(error)) => panic!("the push stream ended: {error}"),
        }
    }
}

#[test]
fn a_page_is_downloaded_cached_by_hash_and_talks_with_the_server() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let b = Connection::join(fixture.address, "bob", "").unwrap();
    let (heard_a, heard_b) = (a.listen().unwrap(), b.listen().unwrap());
    let home = fixture.root.join("cache");
    let cache = UiCache::new(&home, &fixture.address.to_string()).unwrap();
    let (mut files_a, mut files_b) = (a.files().unwrap(), b.files().unwrap());

    // The page: the files the manifest names, of any kind, and nothing else.
    assert!(files_a.ui("plain").unwrap().is_none());
    assert!(matches!(files_a.ui("missing"), Err(Error::Resource)));
    let page = cache.sync(&mut files_a, "hud").unwrap().unwrap();
    assert_eq!(page.index.page.as_deref(), Some("ui/index.html"));
    let paths: Vec<_> = page.index.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "ui/assets/Fonts Folder/Big Font.woff2",
            "ui/index.html",
            "ui/logo.png"
        ]
    );
    assert_eq!(page.read("ui/logo.png").unwrap(), image());
    assert_eq!(
        page.read("UI/Index.html").unwrap(),
        b"<html><body>hud</body></html>"
    );
    assert!(page.read("ui/notes.md").is_none() && page.read("server.lua").is_none());

    // Kept by hash: a second player on this machine, or a second join, downloads nothing.
    let entry = files_b.ui("hud").unwrap().unwrap();
    assert_eq!(entry.hash, page.version);
    assert_eq!(cache.begin("hud", entry).unwrap().left(), 0);
    // A file that is not a running page's is not served, whatever its hash.
    assert!(matches!(
        files_a.blob_chunk(&"0".repeat(64), 10, 0),
        Err(Error::Resource)
    ));
    // The page is part of the resource's version.
    let version = |a: &mut Connection| {
        let running = a.resources().unwrap();
        running
            .iter()
            .find(|r| r.name == "hud")
            .unwrap()
            .version_hash
            .clone()
    };
    let before = version(&mut a);

    // The page calls the server; the server answers it, and talks to that player's page only.
    a.push(&ToServer::NuiCallback {
        resource: "hud".into(),
        name: "ready".into(),
        id: 9,
        body: json!({"hello": "world"}),
    })
    .unwrap();
    let received = packets(&heard_a);
    let id = a.player_id.get();
    assert_eq!(
        received,
        [
            ToClient::NuiMessage {
                resource: "hud".into(),
                data: json!({"action": "open", "echo": "world"}),
            },
            ToClient::NuiFocus {
                resource: "hud".into(),
                focus: true,
                cursor: true,
            },
            ToClient::NuiReply {
                id: 9,
                status: 200,
                body: json!({"ok": true, "player": id}),
            },
        ]
    );
    assert!(no_packets(&heard_b));

    // What nobody registered is answered, not left hanging; another resource's page is refused.
    a.push(&ToServer::NuiCallback {
        resource: "hud".into(),
        name: "nothing".into(),
        id: 10,
        body: json!(null),
    })
    .unwrap();
    assert!(matches!(
        packets(&heard_a).as_slice(),
        [ToClient::NuiReply {
            id: 10,
            status: 404,
            ..
        }]
    ));
    assert!(matches!(
        a.push(&ToServer::NuiCallback {
            resource: "plain".into(),
            name: "ready".into(),
            id: 11,
            body: json!(null),
        }),
        Err(Error::Resource)
    ));

    // A page callback that talks to the page, waits a tick, then answers.
    a.push(&ToServer::NuiCallback {
        resource: "shop".into(),
        name: "ready".into(),
        id: 12,
        body: json!({"hello": "shop"}),
    })
    .unwrap();
    let mut received = packets(&heard_a);
    while received.len() < 3 {
        received.extend(packets(&heard_a));
    }
    assert_eq!(
        received,
        [
            ToClient::NuiMessage {
                resource: "shop".into(),
                data: json!({"action": "open", "echo": "shop"}),
            },
            ToClient::NuiFocus {
                resource: "shop".into(),
                focus: true,
                cursor: true,
            },
            ToClient::NuiReply {
                id: 12,
                status: 200,
                body: json!({"ok": true, "player": id}),
            },
        ]
    );
    assert!(no_packets(&heard_b));

    // To everyone.
    fixture.console.write_all(b"announce hello\n").unwrap();
    for listener in [&heard_a, &heard_b] {
        assert_eq!(
            packets(listener),
            [ToClient::NuiMessage {
                resource: "hud".into(),
                data: json!({"action": "announce", "text": "hello"}),
            }]
        );
    }

    // A changed page is a new version: only what changed is downloaded again.
    std::fs::write(
        fixture.root.join("[ui]/hud/ui/index.html"),
        "<html><body>hud 2</body></html>",
    )
    .unwrap();
    fixture.console.write_all(b"refresh\n").unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    let entry = loop {
        // While the server starts the resource again it has none of that name, and says so.
        match files_a.ui("hud") {
            Ok(Some(entry)) if entry.hash != page.version => break entry,
            Ok(Some(_)) | Err(Error::Resource) => {}
            other => panic!("{other:?}"),
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    };
    let download = cache.begin("hud", entry).unwrap();
    // The index and the page; the image and the font are already here.
    assert_eq!(download.left(), 1);
    let changed = cache.sync(&mut files_a, "hud").unwrap().unwrap();
    assert_eq!(
        changed.read("ui/index.html").unwrap(),
        b"<html><body>hud 2</body></html>"
    );
    assert_ne!(version(&mut a), before);
    cache.prune(&[&changed]).unwrap();
    assert!(page.read("ui/index.html").is_none() && changed.read("ui/logo.png").is_some());
    drop((files_a, files_b));
    drop(a);
    drop(b);
}

/// The packets of `packets` that are not the server's orders, which come on their own (the
/// world's clock, the relationship groups) and are not what these tests look at.
fn not_orders(packets: Vec<ToClient>) -> Vec<ToClient> {
    packets
        .into_iter()
        .filter(|packet| !matches!(packet, ToClient::Order(_)))
        .collect()
}
