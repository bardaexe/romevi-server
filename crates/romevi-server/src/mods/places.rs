// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What each source says of a mod: its versions, and where the file of one lies. Read when the
//! owner enters or updates a mod and when the server looks for newer versions; nothing here is
//! kept that the file's own bytes do not confirm later.

use anyhow::{Context, bail};
use romevi_mods::is_sha256;
use romevi_mods::listing::ViceMods;
use romevi_mods::manifest::Manifest;
use serde_json::Value;

use super::source::Source;
use super::web::Web;

/// The largest answer read of a site.
const MAX_REPLY: u64 = 8 << 20;
/// What `file` writes for the version.
const VERSION: &str = "{version}";
/// Endings of what lies beside a mod in a release and is none.
const BESIDE: [&str; 12] = [
    ".txt", ".md", ".sha256", ".sha512", ".sig", ".asc", ".pdb", ".json", ".tar.gz", ".gz", ".exe",
    ".msi",
];
/// The hash's name in GitHub's `digest`.
const SHA256: &str = "sha256:";

/// One version of a mod as its source tells of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Found {
    pub version: String,
    /// The file's name and address; no address for Vice Mods and the server's own files.
    pub file: String,
    pub url: String,
    pub sha256: Option<String>,
    pub size: Option<u64>,
    pub blake3: Option<String>,
    pub name: String,
    pub creator: String,
    pub license: String,
    pub page: String,
    pub vicemods: Option<ViceMods>,
}

/// `version` of the mod at `source`, or its newest; of a release with several files the one
/// `file` names.
pub(crate) fn find(
    web: &dyn Web,
    source: &Source,
    version: Option<&str>,
    file: Option<&str>,
) -> anyhow::Result<Found> {
    match source {
        Source::GitHub(path) => github(web, path, version, file),
        Source::Codeberg(path) => codeberg(web, path, version, file),
        Source::GitLab(path) => gitlab(web, path, version, file),
        Source::Keystone(path) => keystone(web, path, version),
        Source::ViceMods(path) => vicemods(web, path, version),
        Source::PortWatch(id) => find(web, &portwatch(web, id)?, version, file),
        Source::Own => bail!("the server's own file has no other versions"),
    }
}

fn json(web: &dyn Web, address: &str) -> anyhow::Result<Value> {
    serde_json::from_slice(&web.read(address, MAX_REPLY)?).context("the answer is not JSON")
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// `owner/name` in its two parts.
fn parts(path: &str) -> (String, String) {
    let (owner, name) = path.rsplit_once('/').unwrap_or(("", path));
    (owner.to_owned(), name.to_owned())
}

/// `text` for one part of an address's path.
fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// The release `version` names at `releases`, by its tag as written or with a `v` before it; the
/// newest one at `newest`.
fn release(
    web: &dyn Web,
    newest: &str,
    tagged: &str,
    version: Option<&str>,
) -> anyhow::Result<Value> {
    let Some(version) = version else {
        return json(web, newest).context("its newest release");
    };
    let with = |tag: String| json(web, &format!("{tagged}/{}", encoded(&tag)));
    with(version.to_owned())
        .or_else(|error| with(format!("v{version}")).map_err(|_| error))
        .with_context(|| format!("version {version}"))
}

/// A tag as a version: without its `v`.
pub(crate) fn plain(tag: &str) -> String {
    let rest = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    let numbered = rest.starts_with(|c: char| c.is_ascii_digit());
    if numbered { rest } else { tag }.to_owned()
}

/// A release that does not have the file meant.
#[derive(Debug)]
pub(crate) struct NoFile {
    pub version: String,
    pub why: String,
}

impl std::fmt::Display for NoFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "version {} {}", self.version, self.why)
    }
}

impl std::error::Error for NoFile {}

/// The place among `names` of the file meant: the one `file` names, else the only one that can be
/// a mod.
fn pick(names: &[String], file: Option<&str>, tag: &str) -> Result<usize, NoFile> {
    let version = plain(tag);
    let without = |why: String| NoFile {
        version: version.clone(),
        why,
    };
    if let Some(file) = file {
        let as_plain = file.replace(VERSION, &version);
        let as_tag = file.replace(VERSION, tag);
        let place = names
            .iter()
            .position(|name| *name == as_plain || *name == as_tag);
        return place.ok_or_else(|| {
            without(format!(
                "has no file {as_plain}; it has {}. In file, write {VERSION} where a name has the version",
                names.join(", ")
            ))
        });
    }
    let can_be = |name: &String| !BESIDE.iter().any(|end| name.to_lowercase().ends_with(end));
    let mut mods = (0..names.len()).filter(|at| can_be(&names[*at]));
    match (mods.next(), mods.next()) {
        (Some(only), None) => Ok(only),
        (None, _) => Err(without("has no file that can be a mod".to_owned())),
        _ => Err(without(format!(
            "has several files: write which one, file = \"...\", one of {}",
            names.join(", ")
        ))),
    }
}

/// The file of a release with `assets`, each with `name` and an address under `address`.
fn asset<'a>(
    assets: &'a Value,
    address: &str,
    file: Option<&str>,
    tag: &str,
) -> anyhow::Result<(&'a Value, String, String)> {
    let assets = assets.as_array().map(Vec::as_slice).unwrap_or_default();
    let names: Vec<String> = assets.iter().map(|asset| text(&asset["name"])).collect();
    let at = pick(&names, file, tag)?;
    Ok((&assets[at], names[at].clone(), text(&assets[at][address])))
}

fn github(
    web: &dyn Web,
    path: &str,
    version: Option<&str>,
    file: Option<&str>,
) -> anyhow::Result<Found> {
    let api = format!("https://api.github.com/repos/{path}");
    let releases = format!("{api}/releases");
    let newest = format!("{releases}/latest");
    let release = release(web, &newest, &format!("{releases}/tags"), version)?;
    let tag = text(&release["tag_name"]);
    let (one, name, url) = asset(&release["assets"], "browser_download_url", file, &tag)?;
    let repository = json(web, &api)?;
    let license = text(&repository["license"]["spdx_id"]);
    let digest = text(&one["digest"]).to_lowercase();
    let sha256 = digest.strip_prefix(SHA256).map(str::to_owned);
    Ok(Found {
        version: plain(&tag),
        file: name,
        url,
        sha256: sha256.filter(|hash| is_sha256(hash)),
        size: one["size"].as_u64(),
        name: parts(path).1,
        creator: text(&repository["owner"]["login"]),
        // What GitHub calls a licence it does not know.
        license: if license == "NOASSERTION" {
            String::new()
        } else {
            license
        },
        page: format!("https://github.com/{path}"),
        ..Found::default()
    })
}

fn codeberg(
    web: &dyn Web,
    path: &str,
    version: Option<&str>,
    file: Option<&str>,
) -> anyhow::Result<Found> {
    let api = format!("https://codeberg.org/api/v1/repos/{path}");
    let releases = format!("{api}/releases");
    let newest = format!("{releases}/latest");
    let release = release(web, &newest, &format!("{releases}/tags"), version)?;
    let tag = text(&release["tag_name"]);
    let (one, name, url) = asset(&release["assets"], "browser_download_url", file, &tag)?;
    let repository = json(web, &api)?;
    Ok(Found {
        version: plain(&tag),
        file: name,
        url,
        size: one["size"].as_u64(),
        name: parts(path).1,
        creator: text(&repository["owner"]["login"]),
        license: text(&repository["licenses"][0]),
        page: format!("https://codeberg.org/{path}"),
        ..Found::default()
    })
}

fn gitlab(
    web: &dyn Web,
    path: &str,
    version: Option<&str>,
    file: Option<&str>,
) -> anyhow::Result<Found> {
    let api = format!("https://gitlab.com/api/v4/projects/{}", encoded(path));
    let releases = format!("{api}/releases");
    let newest = format!("{releases}/permalink/latest");
    let release = release(web, &newest, &releases, version)?;
    let tag = text(&release["tag_name"]);
    let (one, name, url) = asset(&release["assets"]["links"], "url", file, &tag)?;
    let direct = text(&one["direct_asset_url"]);
    let project = json(web, &format!("{api}?license=true"))?;
    Ok(Found {
        version: plain(&tag),
        file: name,
        url: if direct.is_empty() { url } else { direct },
        name: parts(path).1,
        creator: parts(path).0,
        license: text(&project["license"]["key"]),
        page: format!("https://gitlab.com/{path}"),
        ..Found::default()
    })
}

/// Keystone's `mod.json` at the top of a repository: it names the file and its hash.
fn keystone(web: &dyn Web, path: &str, version: Option<&str>) -> anyhow::Result<Found> {
    let at = |reference: &str| -> anyhow::Result<Manifest> {
        let address = format!(
            "https://raw.githubusercontent.com/{path}/{}/mod.json",
            encoded(reference)
        );
        Manifest::read(&web.read(&address, MAX_REPLY)?).context("its mod.json cannot be read")
    };
    let manifest = match version {
        None => at("HEAD")?,
        Some(version) => at(&format!("v{version}"))
            .or_else(|_| at(version))
            .with_context(|| format!("version {version}"))?,
    };
    if version.is_some_and(|version| version != manifest.version) {
        bail!("its mod.json says version {}", manifest.version);
    }
    let (url, sha256) = manifest
        .release
        .context("its mod.json names no file with a SHA-256 (release)")?;
    let file = url.rsplit('/').next().unwrap_or_default();
    Ok(Found {
        file: file.split(['?', '#']).next().unwrap_or_default().to_owned(),
        version: manifest.version,
        url,
        sha256: Some(sha256),
        name: manifest.name,
        // The account the repository is under, not what the manifest claims.
        creator: parts(path).0,
        license: manifest.license,
        page: format!("https://github.com/{path}"),
        ..Found::default()
    })
}

/// Vice Mods' public API: name, creator, version and hashes, no file.
fn vicemods(web: &dyn Web, path: &str, version: Option<&str>) -> anyhow::Result<Found> {
    let api = "https://api.vicemods6.com/v1";
    let one = json(web, &format!("{api}/mods/{path}"))?;
    let id = match version {
        None => text(&one["latestVersion"]["id"]),
        Some(version) => {
            let all = json(web, &format!("{api}/mods/{path}/versions"))?;
            let list = all.as_array().or_else(|| all["versions"].as_array());
            let list = list.or_else(|| all["items"].as_array());
            let named = list
                .into_iter()
                .flatten()
                .find(|one| one["version"] == version);
            let named = named.with_context(|| format!("it has no version {version}"))?;
            if named["status"] == "yanked" {
                bail!("its creator took version {version} back");
            }
            text(&named["id"])
        }
    };
    if id.is_empty() {
        bail!("it has no version yet");
    }
    let release = json(web, &format!("{api}/versions/{}", encoded(&id)))?;
    let files = release["files"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let file = files.iter().find(|file| file["role"] == "primary");
    let file = file.or(files.first()).context("this version has no file")?;
    let sha256 = text(&file["sha256"]).to_lowercase();
    if !is_sha256(&sha256) {
        bail!(
            "Vice Mods does not tell its SHA-256: take it from another place, or put its file in path"
        );
    }
    let author = &one["author"];
    let said = [&release["version"], &one["latestVersion"]["version"]].map(text);
    Ok(Found {
        version: said.into_iter().find(|v| !v.is_empty()).unwrap_or_default(),
        file: text(&file["filename"]),
        sha256: Some(sha256),
        size: file["sizeBytes"].as_u64(),
        blake3: file["blake3"]
            .as_str()
            .map(str::to_lowercase)
            .filter(|hash| is_sha256(hash)),
        name: text(&one["name"]),
        creator: text(&author["handle"]),
        license: text(&one["license"]),
        page: format!("https://vicemods6.com/mods/{path}"),
        vicemods: Some(ViceMods {
            version: id,
            file: text(&file["id"]),
        }),
        ..Found::default()
    })
}

/// The repository of mod `id` in PortWatch's list.
fn portwatch(web: &dyn Web, id: &str) -> anyhow::Result<Source> {
    let list = json(web, "https://portwatch-vi.xyz/data/mods.json")?;
    let mods = list["mods"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let one = mods.iter().find(|one| one["id"] == id);
    let repository = text(&one.with_context(|| format!("PortWatch lists no {id}"))?["repo"]);
    let source = Source::of_page(&repository)
        .or_else(|| Source::parse(&format!("github:{repository}")).ok());
    let git = |source: &Source| {
        matches!(
            source,
            Source::GitHub(_) | Source::GitLab(_) | Source::Codeberg(_)
        )
    };
    source
        .filter(git)
        .context("PortWatch names no repository for it")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_of_a_release_is_the_named_one_or_the_only_mod() {
        let names = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let one = names(&["README.md", "benches-1.2.0.zip", "benches.pdb"]);
        assert_eq!(pick(&one, None, "v1.2.0").unwrap(), 1);
        assert_eq!(
            pick(&one, Some("benches-{version}.zip"), "v1.2.0").unwrap(),
            1
        );
        assert!(pick(&one, Some("other.zip"), "v1.2.0").is_err());
        assert!(pick(&names(&["a.zip", "b.zip"]), None, "1").is_err());
        assert!(pick(&names(&["a.exe"]), None, "1").is_err());
        assert_eq!(plain("v1.2"), "1.2");
        assert_eq!(plain("vice"), "vice");
        assert_eq!(encoded("a/b c"), "a%2Fb%20c");
    }
}
