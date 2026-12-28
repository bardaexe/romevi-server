// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a mod comes from, as `mods.toml` writes it: `github:someone/benches`.

/// A place mods come from. What a place says of a mod is never believed about what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The releases of a repository, `owner/name`.
    GitHub(String),
    GitLab(String),
    Codeberg(String),
    /// A repository on GitHub whose `mod.json` (Keystone's form) names the file and its hash.
    Keystone(String),
    /// `owner/slug` at Vice Mods.
    ViceMods(String),
    /// A file in the server's own folder.
    Own,
}

/// The most parts of a repository's path (GitLab has groups inside groups).
const MAX_PARTS: usize = 6;
const MAX_PART: usize = 100;

/// `owner/name`, each part plain letters, digits, `-`, `_` and `.`.
fn repository(path: &str, most: usize) -> Option<String> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let plain = |part: &&str| {
        !part.is_empty()
            && part.len() <= MAX_PART
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
    };
    ((2..=most).contains(&parts.len()) && parts.iter().all(plain)).then(|| parts.join("/"))
}

impl Source {
    /// The source `text` names.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text == "own" {
            return Ok(Self::Own);
        }
        let of = |path: &str, most: usize| {
            repository(path, most).ok_or_else(|| format!("{path:?} is not owner/name"))
        };
        match text.split_once(':') {
            Some(("github", path)) => of(path, 2).map(Self::GitHub),
            Some(("gitlab", path)) => of(path, MAX_PARTS).map(Self::GitLab),
            Some(("codeberg", path)) => of(path, 2).map(Self::Codeberg),
            Some(("keystone", path)) => of(path, 2).map(Self::Keystone),
            Some(("vicemods", path)) => of(path, 2).map(Self::ViceMods),
            _ => Err(
                "a source is github:owner/name, gitlab:, codeberg:, keystone:, vicemods: or own"
                    .to_owned(),
            ),
        }
    }

    /// The source a page's address names: `https://github.com/owner/name` and what is below it.
    pub(crate) fn of_page(address: &str) -> Option<Self> {
        let rest = address.trim().strip_prefix("https://")?;
        let (host, path) = rest.split_once('/')?;
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let two = || {
            let mut parts = path.split('/');
            let (owner, name) = (parts.next()?, parts.next()?);
            repository(&format!("{owner}/{}", name.trim_end_matches(".git")), 2)
        };
        match host
            .trim_start_matches("www.")
            .to_ascii_lowercase()
            .as_str()
        {
            "github.com" => two().map(Self::GitHub),
            "vicemods6.com" => {
                let path = path.strip_prefix("mods/").unwrap_or(path);
                repository(path, 2).map(Self::ViceMods)
            }
            "codeberg.org" => two().map(Self::Codeberg),
            "gitlab.com" => {
                let project = path.split("/-/").next().unwrap_or(path);
                repository(project.trim_end_matches(".git"), MAX_PARTS).map(Self::GitLab)
            }
            _ => None,
        }
    }

    /// The place as launchers and the block list name it.
    pub(crate) fn site(&self) -> &'static str {
        match self {
            Self::GitHub(_) | Self::Keystone(_) => "github",
            Self::GitLab(_) => "gitlab",
            Self::Codeberg(_) => "codeberg",
            Self::ViceMods(_) => romevi_mods::blocked::VICE_MODS,
            Self::Own => "own",
        }
    }

    /// `owner/name`; empty for the server's own.
    pub(crate) fn path(&self) -> &str {
        match self {
            Self::GitHub(path)
            | Self::GitLab(path)
            | Self::Codeberg(path)
            | Self::Keystone(path)
            | Self::ViceMods(path) => path,
            Self::Own => "",
        }
    }
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let place = match self {
            Self::Own => return f.write_str("own"),
            Self::Keystone(_) => "keystone",
            other => other.site(),
        };
        write!(f, "{place}:{}", self.path())
    }
}
