//! Supported set values and their boundary validation. Values are never logged.
use super::Settings;
use anyhow::{Context, bail};

impl Settings {
    pub(super) fn setting(&mut self, key: &str, value: &str) -> anyhow::Result<()> {
        match key {
            "directory_endpoint" => {
                self.directory = Some(value.parse().context("invalid directory endpoint")?)
            }
            // The shared world's population left with protocol 12: an old server.cfg still starts.
            "world_population" => warn!(
                "setting",
                "server.cfg: world_population is no longer used (the shared world's population was removed); remove the line"
            ),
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
            // Empty: no key yet; the server does not start without one.
            "license_key" if value.is_empty() => self.license_key = None,
            "license_key" => {
                if !value.starts_with("romevi_sk_") || value.len() > 96 {
                    bail!("license_key must be the key from the portal (romevi_sk_...)");
                }
                self.license_key = Some(value.to_owned());
            }
            "sv_description" | "sv_tags" | "sv_region" | "sv_icon" | "sv_banner" => {
                super::moved_to_portal(key)
            }
            "verbosity" => {
                let level = crate::log::Level::parse(value)
                    .context("verbosity is error, warn, info, debug or trace")?;
                crate::log::set_level(level);
            }
            // Settings older servers had; set elsewhere now, so a line for them is a mistake.
            "portal_url"
            | "public_game_port"
            | "launcher_files"
            | "game_files"
            | "master_directory"
            | "resources_path"
            | "require_launcher"
            | "accounts_database"
            | "script_database"
            | "world_database"
            | "game_mode"
            | "story_host_profiles" => {
                bail!("{key} is no longer a server.cfg setting; see server.cfg.example")
            }
            // Anything else is a variable for resources (GetConvar). Values are never logged.
            _ => {
                if !(1..=64).contains(&key.len())
                    || !key
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
                {
                    bail!("a variable's name is up to 64 letters, digits, _ - . or :");
                }
                if value.len() > 1024 || value.chars().any(char::is_control) {
                    bail!("a variable's value is up to 1024 characters on one line");
                }
                if self.convars.len() >= 256 && !self.convars.iter().any(|(k, _)| k == key) {
                    bail!("at most 256 variables");
                }
                self.convars.retain(|(k, _)| k != key);
                self.convars.push((key.to_owned(), value.to_owned()));
            }
        }
        Ok(())
    }
}
