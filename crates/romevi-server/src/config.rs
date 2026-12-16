// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use anyhow::{Context, bail};
use romevi_session::resource;
use std::{net::SocketAddr, path::{Path, PathBuf}}; // B-d stub
mod tokenize; // B-d stub
mod values; // B-d stub
pub(crate) use tokenize::words;
#[cfg(test)]
pub(crate) use values::world_setting;
pub(crate) use values::{Takes, WORLD_SETTINGS, check_world_setting, switch};
#[derive(Debug, Default)] pub struct Settings { pub tcp: Option<SocketAddr>, pub udp: Option<SocketAddr>, pub capacity: Option<usize>, pub convars: Vec<(String, String)> } // B-d §1.1 Settings
impl Settings {
    pub fn load(path: &Path) -> anyhow::Result<Self> { todo!("B-d §1.3 load") }
    fn directive(&mut self, root: &Path, args: &[String], stack: &mut Vec<PathBuf>) -> anyhow::Result<()> { todo!("B-d §1.5 directive") }
    /// The UDP address the server listens on, and a warning for the owner if the file says it
    /// the old way: `endpoint_add_udp`; else `endpoint_add_tcp`'s address (older files), with a
    /// warning to rename the line; else [`romevi_session::DEFAULT_ADDRESS`]. When both lines
    /// are there, UDP's wins, and a different TCP address is said to be ignored.
    pub fn listen(&self) -> (SocketAddr, Option<String>) {
        match (self.udp, self.tcp) {
            (Some(udp), Some(tcp)) if tcp != udp => (
                udp,
                Some(format!(
                    "server.cfg: endpoint_add_tcp \"{tcp}\" is ignored; the server listens on UDP {udp} (endpoint_add_udp) only"
                )),
            ),
            (Some(udp), _) => (udp, None),
            (None, Some(tcp)) => (
                tcp,
                Some(format!(
                    "server.cfg: endpoint_add_tcp is now endpoint_add_udp: listening on UDP {tcp}; rename the line, and make sure UDP port {} is open",
                    tcp.port()
                )),
            ),
            (None, None) => (
                romevi_session::DEFAULT_ADDRESS
                    .parse()
                    .expect("the default address parses"),
                None,
            ),
        }
    }
}

/// A server page setting from an older server.cfg: the page is set in the portal now (Manage
/// servers), so the line is skipped with a note instead of stopping the server.
fn moved_to_portal(what: &str) {
    warn!(
        "setting",
        "server.cfg: {what} is ignored; set the server's page in the portal under Manage servers"
    );
}

#[cfg(test)] // B-d stub
mod tests { // B-d stub
    use super::*; // B-d stub
    #[test] // B-d stub
    fn the_listen_address_is_udp_and_an_old_tcp_line_still_starts_the_server() {
        let root = Path::new(".");
        let settings = |lines: &[[&str; 2]]| {
            let mut settings = Settings::default();
            for line in lines {
                let line: Vec<String> = line.iter().map(|w| w.to_string()).collect();
                settings.directive(root, &line, &mut Vec::new()).unwrap();
            }
            settings.listen()
        };
        let address = |text: &str| text.parse::<SocketAddr>().unwrap();
        // Neither: the default, quietly.
        assert_eq!(
            settings(&[]),
            (address(romevi_session::DEFAULT_ADDRESS), None)
        );
        // UDP only: that, quietly.
        assert_eq!(
            settings(&[["endpoint_add_udp", "0.0.0.0:46060"]]),
            (address("0.0.0.0:46060"), None)
        );
        // TCP only (an older file): its address, on UDP, with a word to rename the line.
        let (listen, warning) = settings(&[["endpoint_add_tcp", "0.0.0.0:30120"]]);
        assert_eq!(listen, address("0.0.0.0:30120"));
        assert!(
            warning.as_deref().is_some_and(|w| w.contains(
                "endpoint_add_tcp is now endpoint_add_udp: listening on UDP 0.0.0.0:30120"
            )),
            "{warning:?}"
        );
        // Both, the same: UDP, quietly; different: UDP, and the TCP line is said to be ignored.
        assert_eq!(
            settings(&[
                ["endpoint_add_tcp", "0.0.0.0:46060"],
                ["endpoint_add_udp", "0.0.0.0:46060"]
            ]),
            (address("0.0.0.0:46060"), None)
        );
        let (listen, warning) = settings(&[
            ["endpoint_add_udp", "0.0.0.0:46060"],
            ["endpoint_add_tcp", "0.0.0.0:30120"],
        ]);
        assert_eq!(listen, address("0.0.0.0:46060"));
        assert!(
            warning.as_deref().is_some_and(|w| w.contains("is ignored")),
            "{warning:?}"
        );
        // One line of each at most.
        let mut twice = Settings::default();
        let line = ["endpoint_add_udp".to_owned(), "0.0.0.0:1".to_owned()];
        twice.directive(root, &line, &mut Vec::new()).unwrap();
        assert!(twice.directive(root, &line, &mut Vec::new()).is_err());
    }
    #[test]
    fn every_shared_world_setting_is_a_server_cfg_line_and_bad_values_fail() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let root = std::env::temp_dir().join(format!("romevi-cfg-{}", u64::from_le_bytes(random)));
        std::fs::create_dir_all(&root).unwrap();
        let good = [
            ("population_crowd", "0.5"),
            ("population_traffic", "1.5"),
            ("telemetry", "off"),
            ("hit_rewind_ms", "250"),
            ("vehicle_abandon_seconds", "0"),
            ("ped_dead_remove_seconds", "90"),
            ("routing_bucket_idle_seconds", "600"),
            ("resource_entity_limit", "512"),
            ("resource_ped_limit", "64"),
            ("street_cell_peds", "10"),
            ("street_cell_vehicles", "6"),
            ("street_player_peds", "40"),
            ("street_player_vehicles", "24"),
            ("map_revealed", "off"),
            ("map_idle_entry", "on"),
            ("gun_shops", "off"),
            ("clothing_shops", "on"),
            ("barbers", "off"),
            ("tattoo_shops", "on"),
            ("pawn_shops", "off"),
            ("jewelry_stores", "on"),
            ("convenience_stores", "off"),
            ("liquor_stores", "on"),
            ("restaurants", "off"),
            ("bars", "on"),
            ("mod_shops", "off"),
            ("pay_and_spray", "on"),
            ("car_washes", "off"),
            ("gas_stations", "on"),
            ("clubs", "off"),
            ("banks", "on"),
            ("atms", "off"),
            ("safehouses", "on"),
            ("garages", "off"),
            ("real_estate", "on"),
            ("activities", "off"),
            ("world_events", "on"),
            ("money_start_cash", "500"),
            ("money_start_bank", "2147483647"),
            ("money_from_game", "off"),
            ("interaction_limit", "4096"),
            ("interaction_resource_limit", "100"),
        ];
        assert_eq!(
            good.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            WORLD_SETTINGS.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            "every setting is tried"
        );
        let mut text = "sv_maxclients 64\n".to_owned();
        for (key, value) in good {
            text.push_str(&format!("set {key} \"{value}\"\n"));
        }
        std::fs::write(root.join("server.cfg"), &text).unwrap();
        let settings = Settings::load(&root.join("server.cfg")).unwrap();
        assert_eq!(settings.capacity, Some(64));
        for (key, value) in good {
            assert!(
                settings.convars.iter().any(|(k, v)| k == key && v == value),
                "{key}"
            );
        }
        for (key, value) in [
            ("population_crowd", "2"),
            ("population_traffic", "lots"),
            ("telemetry", "maybe"),
            ("hit_rewind_ms", "1001"),
            ("vehicle_abandon_seconds", "-1"),
            ("ped_dead_remove_seconds", "1.5"),
            ("routing_bucket_idle_seconds", "604801"),
            ("resource_entity_limit", "5000"),
            ("resource_ped_limit", "x"),
            ("street_cell_peds", "65"),
            ("street_cell_vehicles", "-3"),
            ("street_player_peds", "257"),
            ("street_player_vehicles", ""),
            ("map_revealed", "sometimes"),
            ("atms", ""),
            ("money_start_cash", "2147483648"),
            ("money_start_bank", "-1"),
            ("money_from_game", "sometimes"),
            ("interaction_limit", "65537"),
            ("interaction_resource_limit", "-1"),
        ] {
            std::fs::write(root.join("server.cfg"), format!("set {key} \"{value}\"\n")).unwrap();
            let error = format!(
                "{:#}",
                Settings::load(&root.join("server.cfg")).unwrap_err()
            );
            assert!(error.contains(&format!("{key} must be")), "{error}");
        }
        for bad in ["sv_maxclients 1", "sv_maxclients 129"] {
            std::fs::write(root.join("server.cfg"), bad).unwrap();
            let error = format!(
                "{:#}",
                Settings::load(&root.join("server.cfg")).unwrap_err()
            );
            assert!(error.contains("sv_maxclients must be 2 to 128"), "{error}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
} // B-d stub
