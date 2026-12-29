// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files the hosting panel AMP writes (`tools/amp/template/`), read as `serve --config
//! amp.toml` reads them: they win over the owner's server.toml, and a development server never
//! listens to other machines.
use std::fs;
use std::path::PathBuf;

use romevi_server::config::Settings;
use romevi_server::console::REGISTRY;

use crate::development::checked_listen;

/// Each file AMP writes, with the template it writes it from.
const TEMPLATES: [(&str, &str); 3] = [
    (
        "amp.toml",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/amp/template/romevi-serveramp.toml"
        )),
    ),
    (
        "amp-public.toml",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/amp/template/romevi-serverpublic.toml"
        )),
    ),
    (
        "amp-development.toml",
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tools/amp/template/romevi-serverdevelopment.toml"
        )),
    ),
];

/// A server's folder as `init` and AMP leave it, removed when dropped.
struct Instance(PathBuf);

impl Instance {
    /// Started with `start_as`, open to every machine as far as AMP's settings say.
    fn new(start_as: &str) -> Self {
        let mut random = [0u8; 8];
        getrandom::fill(&mut random).unwrap();
        let name = format!("romevi-amp-{:016x}", u64::from_le_bytes(random));
        let instance = Self(std::env::temp_dir().join(name));
        fs::create_dir_all(&instance.0).unwrap();
        Settings::initialize(&instance.0).unwrap();
        let values = [
            ("StartAs", start_as),
            ("ServerName", "Named in AMP"),
            ("MaxPlayers", "64"),
            ("ApplicationIPBinding", "0.0.0.0"),
            ("GamePort", "47123"),
            ("RconAddress", "0.0.0.0"),
            ("RconPort", "47124"),
        ];
        for (file, template) in TEMPLATES {
            let filled = values
                .iter()
                .fold(template.to_owned(), |text, (key, value)| {
                    text.replace(&format!("{{{{{key}}}}}"), value)
                });
            fs::write(instance.0.join(file), filled).unwrap();
        }
        instance
    }

    /// Replaces `from`, which is there once, in `file`.
    fn edit(&self, file: &str, from: &str, to: &str) {
        let path = self.0.join(file);
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text.matches(from).count(), 1, "{from} in {file}");
        fs::write(&path, text.replace(from, to)).unwrap();
    }

    fn load(&self) -> Settings {
        Settings::load(&self.0.join("amp.toml"), &REGISTRY).unwrap()
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The value of the setting with this console name.
fn value<'a>(settings: &'a Settings, name: &str) -> Option<&'a str> {
    let found = settings.convars.iter().find(|(known, _)| known == name);
    found.map(|(_, value)| value.as_str())
}

#[test]
fn what_amp_says_wins_and_the_rest_is_the_owner_s() {
    let instance = Instance::new("amp-public.toml");
    // Even an owner's own development server is a public one while AMP says so.
    instance.edit("server.toml", "# development = false", "development = true");
    instance.edit("server.toml", "\nradius = 30", "\nradius = 17");
    let settings = instance.load();
    assert_eq!(settings.hostname.as_deref(), Some("Named in AMP"));
    assert_eq!(settings.capacity, Some(64));
    assert_eq!(settings.listen().to_string(), "0.0.0.0:47123");
    assert_eq!(value(&settings, "rcon_listen"), Some("0.0.0.0:47124"));
    assert!(!settings.development, "a public server needs its key");
    assert_eq!(settings.license_key, None);
    assert_eq!(settings.voice_radius, Some(17.0), "server.toml's own");
    let once = |name: &str| settings.files.iter().filter(|file| *file == name).count();
    assert_eq!((once("server.toml"), once("permissions.toml")), (1, 1));
}

#[test]
fn a_development_server_under_amp_is_never_open_to_other_machines() {
    let instance = Instance::new("amp-development.toml");
    // The owner's file and AMP's own address are both open: neither counts.
    instance.edit(
        "server.toml",
        "\nlisten = \"127.0.0.1",
        "\nlisten = \"0.0.0.0",
    );
    let settings = instance.load();
    assert!(settings.development);
    let listen = checked_listen(&settings).unwrap();
    assert_eq!(listen.to_string(), "127.0.0.1:47123");
    assert_eq!(value(&settings, "rcon_listen"), Some("127.0.0.1:47124"));

    // A template changed by hand opens nothing either: the server does not start.
    instance.edit("amp-development.toml", "127.0.0.1:47123", "0.0.0.0:47123");
    let error = checked_listen(&instance.load()).unwrap_err().to_string();
    assert!(error.contains("listens on this PC only"), "{error}");
}

#[test]
fn a_development_server_under_amp_refuses_a_license_key() {
    let instance = Instance::new("amp-development.toml");
    instance.edit(
        "secrets.toml",
        "\nlicense_key = \"\"",
        "\nlicense_key = \"romevi_sk_abc\"",
    );
    let error = checked_listen(&instance.load()).unwrap_err().to_string();
    assert!(error.contains("runs without a license"), "{error}");
    assert!(!error.contains("romevi_sk_abc"), "{error}");
}
