// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The players' shared data as resources use it: two real resources in the resource host, on a
//! server whose store keeps what is persisted.
use crate::resources::host::Host;
use romevi_script::ScriptPlayer;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// The account of the player of these tests.
const ACCOUNT: &str = "acc-1";

/// Two resources, `jobs` (which sets the data) and `hud` (which only hears it), and the server
/// they run on.
struct Fixture {
    folder: PathBuf,
    server: crate::Server,
}

impl Fixture {
    fn new(jobs: &str, hud: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-player-data-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        for (name, script) in [("jobs", jobs), ("hud", hud)] {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
            std::fs::write(
                folder.join("server.lua"),
                format!("{}\n{script}", crate::resources::tests::SEEN),
            )
            .unwrap();
        }
        let server = crate::Server::bind(crate::ServerOptions {
            listen: "127.0.0.1:0".parse().unwrap(),
            capacity: 4,
            key: String::new(),
        })
        .unwrap();
        Self {
            folder: root,
            server,
        }
    }

    fn host(&self) -> Host {
        let host = Host::with_world(
            self.folder.clone(),
            self.folder.join("framework.sqlite"),
            vec!["jobs".into(), "hud".into()],
            Some(std::sync::Arc::downgrade(&self.server.shared)),
        )
        .unwrap();
        assert!(host.failed.is_empty(), "{:?}", host.failed);
        host
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn player(account: Option<&str>) -> ScriptPlayer {
    ScriptPlayer {
        id: 1,
        name: "p1".to_owned(),
        identifier: Some("romevi:1".to_owned()),
        coords: Some([1.0, 2.0, 10.0]),
        admin: false,
        account: account.map(str::to_owned),
        dead: Some(false),
        health: Some(200.0),
    }
}

/// The player joins (again): what `jobs`'s joining hook read of their job.
fn join(host: &mut Host, account: Option<&str>) -> Value {
    host.players(vec![player(account)]);
    host.outgoing();
    let seen = crate::resources::tests::seen(host);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0][0], json!("joining"));
    seen[0][1].clone()
}

fn run(host: &mut Host, line: &str) -> Vec<Vec<Value>> {
    host.console(line).unwrap();
    let errors: Vec<String> = host.runtime.errors.iter().cloned().collect();
    assert!(errors.is_empty(), "{errors:#?}");
    host.outgoing();
    crate::resources::tests::seen(host)
}

const JOBS: &str = r#"
    local function r(ok, why) return ok and 'ok' or why end
    Command.Register('set', function()
        local p = Player.Get(1)
        seen('set', r(p:SetData('job', { name = 'police', rank = 2 }, { persist = true })),
            r(p:SetData('mood', 'calm')), p:IsDataPersisted('job'), p:IsDataPersisted('mood'))
    end)
    Command.Register('visit', function()
        seen('visit', r(Player.Get(1):SetData('job', 'chef')), Player.Get(1):IsDataPersisted('job'))
    end)
    Command.Register('clear', function()
        seen('clear', r(Player.Get(1):ClearData()), next(Player.Get(1):GetAllData()) == nil)
    end)
    Command.Register('bad', function()
        seen('bad', (pcall(function() Player.Get(1):SetData('', 1) end)),
            (pcall(function() Player.Get(1):SetData('k', Player.Get(1)) end)),
            (pcall(function() Player.Get(1):SetData('k', 1, { keep = true }) end)))
    end)
    Player.OnJoining(function(player) seen('joining', player:GetData('job')) end)
"#;

const HUD: &str = r#"
    Command.Register('read', function()
        local p = Player.Get(1)
        seen('read', p:GetData('job'), p:GetData('mood'), p:GetAllData())
    end)
    Player.OnDataChanged(function(player, change)
        seen('changed', player.Id, change.key, change.value, change.old, change.persisted, change.resource)
    end)
"#;

#[test]
fn data_is_shared_by_every_resource_and_saved_by_the_latest_setting() {
    let fixture = Fixture::new(JOBS, HUD);
    let mut host = fixture.host();
    assert_eq!(join(&mut host, Some(ACCOUNT)), Value::Null);
    let job = json!({ "name": "police", "rank": 2 });
    let changed = |key: &str, value: Value, persisted: bool| {
        vec![
            json!("changed"),
            json!(1),
            json!(key),
            value,
            Value::Null,
            json!(persisted),
            json!("jobs"),
        ]
    };
    assert_eq!(
        run(&mut host, "set"),
        vec![
            vec![
                json!("set"),
                json!("ok"),
                json!("ok"),
                json!(true),
                json!(false)
            ],
            changed("job", job.clone(), true),
            changed("mood", json!("calm"), false),
        ]
    );
    assert_eq!(
        run(&mut host, "read"),
        vec![vec![
            json!("read"),
            job.clone(),
            json!("calm"),
            json!({ "job": job, "mood": "calm" })
        ]]
    );

    // The player leaves and joins again: the saved job is there before the joining hook runs.
    host.players(Vec::new());
    assert_eq!(join(&mut host, Some(ACCOUNT)), job);
    assert_eq!(run(&mut host, "read")[0][2], Value::Null);

    // Set again without persist: kept for the visit, gone on the next.
    let told = run(&mut host, "visit");
    assert_eq!(told[0], vec![json!("visit"), json!("ok"), json!(false)]);
    host.players(Vec::new());
    assert_eq!(join(&mut host, Some(ACCOUNT)), Value::Null);
    assert!(
        fixture
            .server
            .shared
            .player_data()
            .load(ACCOUNT)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn clearing_and_refusals() {
    let fixture = Fixture::new(JOBS, HUD);
    let mut host = fixture.host();
    assert_eq!(join(&mut host, None), Value::Null);
    // Without a portal account, a persisted entry is refused and nothing changes.
    let told = run(&mut host, "set");
    assert_eq!(
        told[0],
        vec![
            json!("set"),
            json!("no-account"),
            json!("ok"),
            json!(false),
            json!(false)
        ]
    );
    assert_eq!(told.len(), 2, "the answer, then mood's change: {told:?}");
    let told = run(&mut host, "clear");
    assert_eq!(told[0], vec![json!("clear"), json!("ok"), json!(true)]);
    assert_eq!(told[1][2], json!("mood"));
    assert_eq!(told[1][3], Value::Null);
    let told = run(&mut host, "bad");
    assert_eq!(
        told[0],
        vec![json!("bad"), json!(false), json!(false), json!(false)]
    );
}
