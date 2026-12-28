// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a package says of itself: Keystone's `mod.json` and Vice Mods' `vicemod.json`, read
//! tolerantly. It is only shown and used as a suggestion: what the package is, its bytes say.

use serde_json::Value;

use crate::judge::Entry;

/// What a manifest says, each part empty when it says nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub creator: String,
    pub license: String,
    pub entry: Vec<String>,
    /// The ids of the mods it needs.
    pub requires: Vec<String>,
    /// Where a Keystone mod is downloaded, and its SHA-256.
    pub release: Option<(String, String)>,
}

/// The most mods a manifest's needs are read of.
const MAX_REQUIRES: usize = 32;

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

/// A name, or the `name`, `id` or `ref` of a table.
fn one(value: &Value) -> String {
    ["id", "ref", "name"]
        .iter()
        .map(|key| text(&value[*key]))
        .chain([text(value)])
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

/// The names of a list, a table's keys, or the one text.
fn names(value: &Value) -> Vec<String> {
    let found: Vec<String> = match value {
        Value::Array(items) => items.iter().map(one).collect(),
        // A person written as a table; else the needs, each with its versions.
        Value::Object(items) if items.contains_key("name") => vec![text(&items["name"])],
        Value::Object(items) => items.keys().cloned().collect(),
        other => vec![text(other)],
    };
    let kept = found.into_iter().filter(|name| !name.is_empty());
    kept.take(MAX_REQUIRES).collect()
}

fn first(value: &Value, keys: &[&str]) -> String {
    let mut found = keys.iter().map(|key| text(&value[*key]));
    found.find(|found| !found.is_empty()).unwrap_or_default()
}

impl Manifest {
    /// The manifest in `bytes`; none when it is no JSON table.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(bytes).ok()?;
        value.is_object().then(|| {
            let mut creators = ["authors", "author"].iter().map(|key| names(&value[*key]));
            let release = &value["release"];
            let (url, sha256) = (text(&release["url"]), text(&release["sha256"]));
            let sha256 = sha256.to_ascii_lowercase();
            Self {
                id: first(&value, &["id", "slug"]),
                name: first(&value, &["name", "displayName"]),
                version: first(&value, &["version"]),
                creator: creators
                    .find(|found| !found.is_empty())
                    .unwrap_or_default()
                    .join(", "),
                license: first(&value, &["license", "licence"]),
                entry: names(&value["entry"]),
                requires: names(&value["requires"]),
                release: (!url.is_empty() && crate::is_sha256(&sha256)).then_some((url, sha256)),
            }
        })
    }

    /// The first one of `manifests` that can be read, else an empty one.
    pub fn of(manifests: &[Entry]) -> Self {
        manifests
            .iter()
            .find_map(|entry| Self::read(&entry.bytes))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_is_read_in_the_forms_it_is_written_in() {
        let json = format!(
            r#"{{"id":"benches","name":"Benches","version":"1.2.0","authors":["one",{{"name":"two"}}],
                "license":"MIT","entry":"b.dll","requires":{{"core":">=1"}},
                "release":{{"url":"https://github.com/a/b/c.zip","sha256":"{}"}}}}"#,
            "AB".repeat(32)
        );
        let manifest = Manifest::read(json.as_bytes()).unwrap();
        assert_eq!(manifest.creator, "one, two");
        assert_eq!(manifest.entry, ["b.dll"]);
        assert_eq!(manifest.requires, ["core"]);
        assert_eq!(manifest.release.unwrap().1, "ab".repeat(32));
        assert_eq!(Manifest::read(b"{}"), Some(Manifest::default()));
        assert_eq!(Manifest::read(b"[1]"), None);
        assert_eq!(Manifest::read(b"no"), None);
    }
}
