//! A headless client against a real server on a loopback socket: a resource's page (NUI) is
//! downloaded and cached by hash, the server talks to it and it calls the server back.

use romevi_server::{Server, ServerOptions};
use romevi_session::{
    Connection, Error,
    packet::{ToClient, ToServer},
    resource::{cache::Cache, ui_cache::UiCache},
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
        let root = std::env::temp_dir().join(format!("romevi-nui-tcp-{}", std::process::id()));
        let hud = root.join("[ui]/hud");
        std::fs::create_dir_all(hud.join("ui/assets/Fonts Folder")).unwrap();
        std::fs::write(
            hud.join("manifest.lua"),
            "server_script 'server.lua'\nui_page 'ui/index.html'\nfiles { 'ui/index.html', 'ui/**/*.png', 'ui/assets/**' }",
        )
        .unwrap();
        std::fs::write(
            hud.join("server.lua"),
            r#"
            RegisterNUICallback('ready', function(data, cb)
                SendNUIMessage(source, { action = 'open', echo = data.hello })
                SetNuiFocus(source, true, true)
                cb({ ok = true, player = source })
            end)
            RegisterCommand('announce', function(_, args)
                SendNUIMessage(-1, { action = 'announce', text = args[1] })
            end, true)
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
        std::fs::create_dir_all(root.join("plain")).unwrap();
        std::fs::write(
            root.join("plain/manifest.lua"),
            "server_script 'server.lua'",
        )
        .unwrap();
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
                vec!["hud".into(), "plain".into()],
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

/// Poll until the server says packets wait, then take them all.
fn packets(connection: &mut Connection) -> Vec<ToClient> {
    let until = Instant::now() + Duration::from_secs(5);
    while connection.snapshot().unwrap().packets == 0 {
        assert!(Instant::now() < until, "no packet arrived");
    }
    let mut taken = Vec::new();
    while let Some(packet) = connection.pull().unwrap() {
        taken.push(packet);
    }
    taken
}

#[test]
fn a_page_is_downloaded_cached_by_hash_and_talks_with_the_server() {
    let mut fixture = Fixture::start();
    let mut a = Connection::join(fixture.address, "alice", "").unwrap();
    let mut b = Connection::join(fixture.address, "bob", "").unwrap();
    let home = fixture.root.join("cache");
    let cache = UiCache::new(&home, &fixture.address.to_string()).unwrap();

    // The page: the files the manifest names, of any kind, and nothing else.
    assert!(a.ui("plain").unwrap().is_none());
    assert!(matches!(a.ui("missing"), Err(Error::Resource)));
    let page = cache.sync(&mut a, "hud").unwrap().unwrap();
    assert_eq!(page.index.page, "ui/index.html");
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
    let entry = b.ui("hud").unwrap().unwrap();
    assert_eq!(entry.hash, page.version);
    assert_eq!(cache.begin("hud", entry).unwrap().left(), 0);
    // A file that is not a running page's is not served, whatever its hash.
    assert!(matches!(
        a.blob_chunk(&"0".repeat(64), 10, 0),
        Err(Error::Resource)
    ));
    // The page is part of the resource's version.
    let scripts = Cache::new(&home, &fixture.address.to_string()).unwrap();
    let version = scripts.sync(&mut a).unwrap()[0].info.version_hash.clone();

    // The page calls the server; the server answers it, and talks to that player's page only.
    a.push(&ToServer::NuiCallback {
        resource: "hud".into(),
        name: "ready".into(),
        id: 9,
        body: json!({"hello": "world"}),
    })
    .unwrap();
    let received = packets(&mut a);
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
    assert_eq!(b.snapshot().unwrap().packets, 0);
    assert!(b.pull().unwrap().is_none());

    // What nobody registered is answered, not left hanging; another resource's page is refused.
    a.push(&ToServer::NuiCallback {
        resource: "hud".into(),
        name: "nothing".into(),
        id: 10,
        body: json!(null),
    })
    .unwrap();
    assert!(matches!(
        packets(&mut a).as_slice(),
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

    // To everyone.
    fixture.console.write_all(b"announce hello\n").unwrap();
    for connection in [&mut a, &mut b] {
        assert_eq!(
            packets(connection),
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
        let entry = a.ui("hud").unwrap().unwrap();
        if entry.hash != page.version {
            break entry;
        }
        assert!(Instant::now() < until);
    };
    let download = cache.begin("hud", entry).unwrap();
    // The index and the page; the image and the font are already here.
    assert_eq!(download.left(), 1);
    let changed = cache.sync(&mut a, "hud").unwrap().unwrap();
    assert_eq!(
        changed.read("ui/index.html").unwrap(),
        b"<html><body>hud 2</body></html>"
    );
    assert_ne!(scripts.sync(&mut a).unwrap()[0].info.version_hash, version);
    cache.prune(&[&changed]).unwrap();
    assert!(page.read("ui/index.html").is_none() && changed.read("ui/logo.png").is_some());
    drop(a);
    drop(b);
}
