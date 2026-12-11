//! Supported set values and their boundary validation. Values are never logged.
use super::Settings;
use anyhow::{bail, Context};
use std::path::Path;

impl Settings {
    pub(super) fn setting(&mut self, root: &Path, key: &str, value: &str) -> anyhow::Result<()> {
        match key {
            "launcher_files" => self.launcher_files = Some(root.join(value)),
            "game_files" => self.game_files = Some(root.join(value)),
            "master_directory" => {
                self.master_directory = match value {
                    "true" | "1" => true,
                    "false" | "0" => false,
                    _ => bail!("master_directory must be true or false"),
                }
            }
            "identity_broker" => {
                self.identity_broker =
                    Some(value.parse().context("invalid identity broker endpoint")?)
            }
            "identity_broker_key" => {
                if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    bail!("invalid identity broker public key");
                }
                self.identity_broker_key = Some(value.to_owned());
            }
            "directory_endpoint" => {
                self.directory = Some(value.parse().context("invalid directory endpoint")?)
            }
            "public_game_port" => {
                let port: u16 = value.parse().context("invalid public game port")?;
                if port < 1024 {
                    bail!("public game port must be 1024 or higher");
                }
                self.public_port = Some(port);
            }
            "story_host_profiles" => {
                self.story_hosts = if value.is_empty() {
                    Vec::new()
                } else {
                    value
                        .split(',')
                        .map(|id| id.trim().parse::<u64>().context("invalid host profile id"))
                        .collect::<anyhow::Result<Vec<_>>>()?
                };
                if self.story_hosts.len() > 64 || self.story_hosts.contains(&0) {
                    bail!("invalid Story host profile list");
                }
            }
            "game_mode" => self.mode = Some(value.parse()?),
            "resources_path" => self.resources = Some(root.join(value)),
            "accounts_database" => self.accounts = Some(root.join(value)),
            "script_database" => self.script_database = Some(root.join(value)),
            "world_database" => self.world_database = Some(root.join(value)),
            "world_population" => self.world_population = Some(root.join(value)),
            "world_weather" => {
                self.world_weather = Some(value.parse().context("invalid weather hash")?)
            }
            "voice_radius" => {
                let radius: f32 = value.parse().context("invalid voice radius")?;
                if !radius.is_finite() || !(1.0..=100.0).contains(&radius) {
                    bail!("voice radius must be 1 to 100 metres");
                }
                self.voice_radius = Some(radius);
            }
            "require_launcher" => {
                self.require_launcher = match value {
                    "true" | "1" => true,
                    "false" | "0" => false,
                    _ => bail!("require_launcher must be true or false"),
                }
            }
            "license_key" => {
                if !value.starts_with("romevi_sk_") || value.len() > 96 {
                    bail!("license_key must be the key from the portal (romevi_sk_...)");
                }
                self.license_key = Some(value.to_owned());
            }
            "portal_url" => {
                if !value.starts_with("https://") && !value.starts_with("http://") {
                    bail!("portal_url must be the portal's address, like https://portal.romevi.net");
                }
                self.portal_url = Some(value.to_owned());
            }
            _ => bail!("unsupported setting; see server.cfg.example (values are not logged)"),
        }
        Ok(())
    }
}
