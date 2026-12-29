// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! ViperMods' public list of mods (viper-mods.com), the one its site offers to programs. It gives
//! the newest file of a mod it holds, sometimes older ones too, each with its SHA-256; of other
//! mods it knows only the project.

use anyhow::{Context, bail};
use romevi_mods::is_sha256;
use serde_json::Value;

use super::places::{Found, find, json, pick, plain, repository, text};
use super::source::Source;
use super::web::Web;

const LIST: &str = "https://viper-mods.com/mods.json";
/// The mods' pages lie below it.
const PAGES: &str = "https://viper-mods.com/mods/";
/// The addresses of files that stay when a newer version is out begin like this; any other gives
/// the newest file, whatever version it names.
const LASTING: &str = "https://viper-mods.com/mods/v/";

/// `version` of the mod `id`, or its newest.
pub(super) fn vipermods(
    web: &dyn Web,
    id: &str,
    version: Option<&str>,
    file: Option<&str>,
) -> anyhow::Result<Found> {
    let list = json(web, LIST)?;
    let Some(one) = named(&list["mods"], id) else {
        let moved = [
            &named(&list["replaced"], id).unwrap_or(&Value::Null)["replacedBy"],
            &list["reservedSlugs"][id]["modId"],
        ];
        let moved = moved.into_iter().map(text).find(|new| !new.is_empty());
        match moved.and_then(|new| Source::parse(&format!("vipermods:{new}")).ok()) {
            Some(new) => bail!("ViperMods has it under another name now: source = \"{new}\""),
            None => bail!("ViperMods lists no {id}"),
        }
    };
    if text(&one["url"]).is_empty() {
        let project = text(&one["externalUrl"]);
        let source = repository(&project).with_context(|| {
            format!("ViperMods has no file of it, only a link to {project:?}, which is no project on GitHub, GitLab or Codeberg")
        })?;
        return find(web, &source, version, file);
    }
    // Its own kind of mod says so by having no framework; those of others name theirs.
    if text(&one["framework"]).is_empty() {
        bail!(
            "it is made for VIper's own loader and does nothing without it; ROME VI loads mods itself and cannot use it"
        );
    }
    let release = release(one, version)?;
    let (version, url) = (plain(&text(&release["version"])), text(&release["url"]));
    let name = url.split(['?', '#']).next().unwrap_or_default();
    let name = name.rsplit('/').next().unwrap_or_default().to_owned();
    pick(std::slice::from_ref(&name), file, &version)?;
    let sha256 = text(&release["sha256"]).to_lowercase();
    if !is_sha256(&sha256) {
        bail!("ViperMods does not tell the SHA-256 of its file");
    }
    Ok(Found {
        version,
        file: name,
        url,
        sha256: Some(sha256),
        size: release["size"].as_u64(),
        name: text(&one["name"]),
        creator: text(&one["author"]["name"]),
        license: text(&one["license"]),
        page: format!("{PAGES}{id}"),
        ..Found::default()
    })
}

fn named<'a>(mods: &'a Value, id: &str) -> Option<&'a Value> {
    mods.as_array()?.iter().find(|one| one["id"] == id)
}

/// The newest version of `one`, or the one called `version` among those still there.
fn release<'a>(one: &'a Value, version: Option<&str>) -> anyhow::Result<&'a Value> {
    let Some(version) = version else {
        return Ok(one);
    };
    let older = one["history"].as_array().into_iter().flatten();
    let mut there = std::iter::once(one).chain(older);
    there
        .find(|release| plain(&text(&release["version"])) == version)
        .with_context(|| {
            format!(
                "ViperMods no longer has version {version}, only {} and what it keeps of older ones",
                text(&one["version"])
            )
        })
}

/// Whether the file at `address` is replaced there by the one of the next version.
pub(super) fn passes(address: &str) -> bool {
    address.starts_with(PAGES) && !address.starts_with(LASTING)
}
