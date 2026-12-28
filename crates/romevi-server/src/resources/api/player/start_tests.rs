// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource that starts while players are connected sees them from its first line, through
//! `Player.All`, `Player.Get` and `Player.Count`, and hears no `Player.OnJoining` for them:
//! started on its own (`start`, `restart`, `ensure`) or with every other one (`refresh`).
use crate::resources::host::Host;
use romevi_script::ScriptPlayer;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

static NEXT: AtomicU64 = AtomicU64::new(1);

/// What the resource checks at its top level: the two players are there, as objects. A joining
/// handler for them would be an error.
const SCRIPT: &str = r#"
local all = Player.All()
assert(#all == 2 and Player.Count() == 2, 'two players from the first line, not ' .. #all)
assert(all[1] == Player.Get(1) and all[2] == Player.Get(2) and all[1].Name == 'p1')
assert(Player.GetByAccount('acc2') == all[2])
assert(all[1]:IsConnected() and all[1]:GetPosition() == Vector3(1.0, 2.0, 10.0))
Player.OnJoining(function(player)
    if player.Id ~= 3 then error('heard ' .. tostring(player) .. ', who was already here') end
    print('joined ' .. player.Name)
end)
"#;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "romevi-start-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        // A folder left by an earlier process of the same id is emptied first.
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let folder = root.join("late");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.toml"), "scripts = ['server.lua']").unwrap();
        std::fs::write(folder.join("server.lua"), SCRIPT).unwrap();
        Self(root)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn player(id: u64) -> ScriptPlayer {
    ScriptPlayer {
        id,
        name: format!("p{id}"),
        identifier: Some(format!("romevi:{id}")),
        coords: Some([1.0, 2.0, 10.0]),
        admin: false,
        account: Some(format!("acc{id}")),
        dead: Some(false),
        health: Some(200.0),
    }
}

fn clean(host: &Host) {
    assert!(host.failed.is_empty(), "{:?}", host.failed);
    assert!(host.runtime.errors.is_empty(), "{:#?}", host.runtime.errors);
}

#[test]
fn a_resource_started_while_players_are_here_sees_them_at_its_top_level() {
    let fixture = Fixture::new();
    // The server starts with nothing to run; two players join.
    let mut host = Host::with_starts(
        fixture.0.clone(),
        fixture.0.join("framework.sqlite"),
        Vec::new(),
    )
    .unwrap();
    host.players(vec![player(1), player(2)]);

    // Each way a resource starts: its top level finds both players (an assert there fails the
    // start), and no joining handler runs for them.
    host.console("start late").unwrap();
    clean(&host);
    host.console("restart late").unwrap();
    clean(&host);
    host.console("refresh").unwrap();
    clean(&host);
    assert_eq!(host.running_names(), ["late"]);

    // A player who arrives afterwards is heard.
    host.players(vec![player(1), player(2), player(3)]);
    clean(&host);
    let said: Vec<String> = host
        .runtime
        .drain()
        .into_iter()
        .filter_map(|out| match out {
            romevi_script::Outbound::Log { message, .. } => Some(message),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["joined p3"]);
}
