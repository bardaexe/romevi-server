//! Supported set values and their boundary validation. Values are never logged.
use super::Settings;
use anyhow::{bail, Context};
use std::path::Path;

impl Settings {
    pub(super) fn setting(&mut self, root: &Path, key: &str, value: &str) -> anyhow::Result<()> {
        match key {
            "directory_endpoint" => {
                self.directory = Some(value.parse().context("invalid directory endpoint")?)
            }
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
            // Empty: no key yet; the server does not start without one.
            "license_key" if value.is_empty() => self.license_key = None,
            "license_key" => {
                if !value.starts_with("romevi_sk_") || value.len() > 96 {
                    bail!("license_key must be the key from the portal (romevi_sk_...)");
                }
                self.license_key = Some(value.to_owned());
            }
            "sv_description" => self.page.description(value)?,
            "sv_tags" => self.page.tags(value)?,
            "sv_region" => self.page.region(value)?,
            "sv_icon" | "sv_banner" => {
                self.page.picture(root, &key["sv_".len()..], value)?
            }
            _ => bail!("unsupported setting; see server.cfg.example (values are not logged)"),
        }
        Ok(())
    }
}
