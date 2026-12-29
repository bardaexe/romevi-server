// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use crate::{Server, ServerOptions, config::When, console::REGISTRY};

fn server() -> Server {
    Server::bind(ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap()
}

fn run(server: &Server, line: &str) -> Ran {
    Console::run(&server.operate(), "Ana", line)
}

#[test]
fn a_line_from_the_panel_is_answered_as_on_the_console() {
    let server = server();
    assert!(run(&server, "sv_hostname My server").ok);
    let status = run(&server, "status");
    assert!(status.ok && status.lines.iter().any(|line| line.contains("My server")));
    assert!(!run(&server, "statsu").ok);
}

/// Every setting the server has whose name is kept: a new one of `[rcon]` is tried too.
#[test]
fn no_line_changes_what_is_kept_for_the_servers_machine() {
    let server = server();
    let kept: Vec<_> = REGISTRY
        .settings()
        .filter(|setting| changed_here_only(setting.name))
        .collect();
    let live = |name: &str| {
        let found = kept.iter().find(|setting| setting.name == name);
        found.is_some_and(|setting| setting.when == When::Live)
    };
    assert!(live("rcon_players"), "the one a line could change at once");
    for name in ["database_host", "database_tls", "backup_folder"] {
        assert!(
            kept.iter().any(|setting| setting.name == name),
            "{name} is kept"
        );
    }
    for setting in &kept {
        for line in [
            format!("set {} off", setting.name),
            format!("/SET {} off", setting.name),
            format!("unset {}", setting.name),
        ] {
            assert_eq!(run(&server, &line).lines, [KEPT_HERE], "{line}");
        }
    }
    assert!(server.shared.convars.read().unwrap().is_empty());
    // The owner's own window still may.
    crate::console::execute(&server.shared, "set rcon_players off");
    assert_eq!(server.shared.convars.read().unwrap()["rcon_players"], "off");
}

#[test]
fn a_file_that_has_a_kept_setting_is_not_applied_from_the_panel() {
    let mut random = [0u8; 8];
    getrandom::fill(&mut random).unwrap();
    let name = format!("romevi-from-panel-{:x}", u64::from_le_bytes(random));
    let folder = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("rcon.toml"), "[rcon]\nplayers = false\n").unwrap();
    std::fs::write(folder.join("plain.toml"), "[voice]\nradius = 30\n").unwrap();
    let server = server();
    server.set_config_directory(folder.clone());
    let refused = run(&server, "exec rcon.toml");
    let applied = run(&server, "exec plain.toml");
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(refused.lines, [KEPT_HERE]);
    assert!(server.shared.convars.read().unwrap().is_empty());
    assert_ne!(applied.lines, [KEPT_HERE]);
}
