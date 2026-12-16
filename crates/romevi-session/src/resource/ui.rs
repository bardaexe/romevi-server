// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A resource's page (NUI): the files a player's game shows as HTML over the game.
//!
//! A resource with `ui_page` has a UI bundle: the page and every file `files` lists (HTML,
//! CSS, JavaScript, images, fonts...). The server describes it with an index (JSON: the page
//! and each file's path, size and BLAKE3 hash) and sends the index and the files as blobs,
//! each named by its hash (`UI`, `BLOB`, on the connection's files stream: [`crate::files`]). A
//! game keeps them by hash and downloads only what it does not have.
use super::{PathProblem, hash, is_device, validate_hash};
use crate::Error;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The most files one resource's page may use.
pub const MAX_FILES: usize = 2048;
/// The largest single file of a page.
pub const MAX_FILE: usize = 16 * 1024 * 1024;
/// The most one resource's page may weigh, all files together.
pub const MAX_BUNDLE: usize = 64 * 1024 * 1024;
/// The most every running resource's pages may weigh together.
pub const MAX_DOWNLOAD: usize = 256 * 1024 * 1024;
/// The largest index (the list of a page's files).
pub const MAX_INDEX: usize = 1024 * 1024;
/// How many bytes of a blob one `BLOB` request answers with.
pub const BLOB_CHUNK: usize = 256 * 1024;
/// The most sites on the web one page may reach (`ui_sites`).
pub const MAX_SITES: usize = 32;
/// The longest label of a host name (RFC 1035).
const MAX_LABEL: usize = 63;
/// The longest host name (RFC 1035).
const MAX_HOST: usize = 253;
/// HTTPS's port, left out of a site's text.
const HTTPS_PORT: u16 = 443;
/// The longest path of a page's file.
const MAX_PATH: usize = 192;

/// One file of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiFile {
    pub path: String,
    pub size: usize,
    pub hash: String,
}

/// A resource's page and the files it may load.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UiIndex {
    /// The page shown, one of `files`.
    pub page: String,
    pub files: Vec<UiFile>,
    /// The sites on the web the page may reach (`ui_sites` in the manifest), each
    /// `https://host`, `https://host:port` or `https://*.host` ([`check_site`]). None: the page
    /// reaches nothing beyond its own files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<String>,
}

/// Why a `ui_sites` entry is refused, or `Ok` with the site as it is kept (lowercase).
///
/// A site is `https://` and a host name, with a port if it is not 443, or `https://*.` and a
/// host name for it and every name under it. No path, no other scheme (a page's traffic is
/// encrypted or not sent), no address in digits and no name of this machine or network.
pub fn check_site(site: &str) -> Result<String, String> {
    let refuse = |why: &str| Err(format!("`{site}` {why}"));
    let lower = site.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://") else {
        return refuse("is not https://<host>: a page reaches sites over https only");
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    if rest.contains(['/', '?', '#', '@']) {
        return refuse("has more than a host: write the site alone, without a path");
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => match port.parse::<u16>() {
            Ok(port) if port > 0 => (host, Some(port)),
            _ => return refuse("has a port that is not a number from 1 to 65535"),
        },
        None => (rest, None),
    };
    let name = host.strip_prefix("*.").unwrap_or(host);
    let labels: Vec<&str> = name.split('.').collect();
    let label_ok = |label: &&str| {
        !label.is_empty()
            && label.len() <= MAX_LABEL
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if name.len() > MAX_HOST || labels.len() < 2 || !labels.iter().all(label_ok) {
        return refuse("is not a host name on the web (like https://cdn.example.com)");
    }
    if labels
        .iter()
        .all(|label| label.bytes().all(|b| b.is_ascii_digit()))
        || labels
            .last()
            .is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit()))
    {
        return refuse("is an address in digits: name the site instead");
    }
    if matches!(
        *labels.last().unwrap_or(&""),
        "localhost" | "local" | "lan" | "internal" | "home" | "corp" | "intranet" | "arpa"
    ) {
        return refuse("is a name of this machine or its network, which pages cannot reach");
    }
    Ok(match port {
        Some(port) if port != HTTPS_PORT => format!("https://{host}:{port}"),
        _ => format!("https://{host}"),
    })
}

/// Whether `site` (as [`check_site`] keeps it) lets a page reach `host` on `port`.
pub fn site_allows(site: &str, host: &str, port: u16) -> bool {
    let Some(rest) = site.strip_prefix("https://") else {
        return false;
    };
    let (pattern, wanted) = match rest.rsplit_once(':') {
        Some((pattern, port)) => (pattern, port.parse().unwrap_or(0)),
        None => (rest, HTTPS_PORT),
    };
    if port != wanted {
        return false;
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    match pattern.strip_prefix("*.") {
        Some(name) => host == name || host.ends_with(&format!(".{name}")),
        None => host == pattern,
    }
}

/// The index as the server names it in `UI`: how long it is and its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEntry {
    pub size: usize,
    pub hash: String,
}

/// Why a page's file path is refused. Looser than a script's path: pages come from web
/// tooling, whose file names have capitals, spaces and other punctuation.
pub fn check_path(path: &str) -> Result<(), PathProblem> {
    let problem = |make: fn(String) -> PathProblem| Err(make(path.to_owned()));
    if path.len() > MAX_PATH {
        return problem(PathProblem::TooLong);
    }
    if path.starts_with('@') {
        return problem(PathProblem::OtherResource);
    }
    // What no file system on a player's machine stores in a name.
    let refused = |c: &char| c.is_control() || matches!(c, '\\' | ':' | '"' | '<' | '>' | '|');
    if let Some(c) = path.chars().find(|c| refused(c) || matches!(c, '*' | '?')) {
        return match c {
            '*' | '?' => problem(PathProblem::Wildcard),
            c => Err(PathProblem::Character(path.to_owned(), c)),
        };
    }
    for part in path.split('/') {
        if part.is_empty() {
            return problem(PathProblem::Empty);
        }
        if part == "." || part == ".." {
            return problem(PathProblem::Dots);
        }
        // Windows drops a trailing dot or space, so two names would be one file.
        if part.ends_with(['.', ' ']) {
            return problem(PathProblem::TrailingDot);
        }
        if is_device(part) {
            return problem(PathProblem::Device);
        }
    }
    Ok(())
}

impl UiIndex {
    /// The index of `files` (path → bytes) shown through `page`.
    pub fn build(page: &str, files: &BTreeMap<String, Vec<u8>>) -> Result<Self, Error> {
        let index = Self {
            page: page.to_owned(),
            files: files
                .iter()
                .map(|(path, bytes)| UiFile {
                    path: path.clone(),
                    size: bytes.len(),
                    hash: hash(bytes),
                })
                .collect(),
            sites: Vec::new(),
        };
        index.check()?;
        Ok(index)
    }

    /// The bytes sent to players; their hash names this version of the page.
    /// The bytes are the index's compact JSON, so the same index always gives the same bytes.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let bytes = serde_json::to_vec(self).map_err(|_| Error::BadFrame)?;
        if bytes.len() > MAX_INDEX {
            return Err(Error::BadFrame);
        }
        Ok(bytes)
    }

    /// Read an index a server sent, refusing anything out of bounds.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() > MAX_INDEX {
            return Err(Error::BadFrame);
        }
        let index: Self = serde_json::from_slice(bytes).map_err(|_| Error::BadFrame)?;
        index.check()?;
        Ok(index)
    }

    fn check(&self) -> Result<(), Error> {
        if self.files.is_empty() || self.files.len() > MAX_FILES {
            return Err(Error::BadFrame);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut total = 0usize;
        for file in &self.files {
            check_path(&file.path).map_err(|_| Error::BadFrame)?;
            validate_hash(&file.hash)?;
            total = total.checked_add(file.size).ok_or(Error::BadFrame)?;
            if file.size > MAX_FILE || !seen.insert(file.path.to_ascii_lowercase()) {
                return Err(Error::BadFrame);
            }
        }
        if total > MAX_BUNDLE || self.file(&self.page).is_none() {
            return Err(Error::BadFrame);
        }
        if self.sites.len() > MAX_SITES
            || self
                .sites
                .iter()
                .any(|site| check_site(site).as_deref() != Ok(site.as_str()))
        {
            return Err(Error::BadFrame);
        }
        Ok(())
    }

    /// The file a page asks for by path. Web servers on Windows ignore case, and many pages
    /// are written against one, so an exact match is preferred and a case-blind one accepted.
    pub fn file(&self, path: &str) -> Option<&UiFile> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .or_else(|| {
                self.files
                    .iter()
                    .find(|file| file.path.eq_ignore_ascii_case(path))
            })
    }

    /// Every byte of the page.
    pub fn size(&self) -> usize {
        self.files.iter().map(|file| file.size).sum()
    }
}

/// The content type a page's file is served with, by its extension.
pub fn mime(path: &str) -> &'static str {
    let extension = path
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" | "map" => "application/json",
        "txt" | "lua" => "text/plain",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "eot" => "application/vnd.ms-fontobject",
        "mp3" => "audio/mpeg",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "wasm" => "application/wasm",
        "xml" => "application/xml",
        _ => "application/octet-stream",
    }
}

/// Whether `path` matches the manifest pattern `pattern`, as a glob: `*` is any run of
/// characters inside one folder name, `**` any run across folders (`ui/**.png`, `ui/**/*`).
pub fn glob(pattern: &str, path: &str) -> bool {
    fn matches(pattern: &[u8], path: &[u8]) -> bool {
        match pattern {
            [] => path.is_empty(),
            [b'*', b'*', b'/', rest @ ..] => {
                // Zero or more whole folders.
                matches(rest, path)
                    || (0..path.len())
                        .filter(|&i| path[i] == b'/')
                        .any(|i| matches(rest, &path[i + 1..]))
            }
            [b'*', b'*', rest @ ..] => (0..=path.len()).any(|i| matches(rest, &path[i..])),
            [b'*', rest @ ..] => (0..=path.len())
                .take_while(|&i| i == 0 || path[i - 1] != b'/')
                .any(|i| matches(rest, &path[i..])),
            [c, rest @ ..] => path.first() == Some(c) && matches(rest, &path[1..]),
        }
    }
    matches(pattern.as_bytes(), path.as_bytes())
}

/// Whether a manifest entry is a pattern rather than one file's path.
pub fn is_glob(pattern: &str) -> bool {
    pattern.contains('*')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(entries: &[(&str, &[u8])]) -> BTreeMap<String, Vec<u8>> {
        entries
            .iter()
            .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
            .collect()
    }

    #[test]
    fn an_index_round_trips_and_names_its_page() {
        let files = files(&[
            ("ui/index.html", b"<html></html>"),
            ("ui/assets/Gilroy Bold.woff2", &[0, 159, 146, 150]),
        ]);
        let index = UiIndex::build("ui/index.html", &files).unwrap();
        let bytes = index.encode().unwrap();
        assert_eq!(UiIndex::parse(&bytes).unwrap(), index);
        assert_eq!(index.size(), 17);
        assert_eq!(index.file("UI/Index.HTML").unwrap().path, "ui/index.html");
        assert!(index.file("ui/missing.css").is_none());
        // The page must be one of the files.
        assert!(UiIndex::build("ui/other.html", &files).is_err());
    }

    #[test]
    fn an_index_out_of_bounds_is_refused() {
        let parse = |json: serde_json::Value| UiIndex::parse(json.to_string().as_bytes());
        let hash = "0".repeat(64);
        let file =
            |path: &str, size: usize| serde_json::json!({"path": path, "size": size, "hash": hash});
        assert!(parse(serde_json::json!({"page": "a.html", "files": [file("a.html", 1)]})).is_ok());
        for bad in [
            serde_json::json!({"page": "a.html", "files": []}),
            serde_json::json!({"page": "a.html", "files": [file("../a.html", 1)]}),
            serde_json::json!({"page": "a.html", "files": [file("a.html", MAX_FILE + 1)]}),
            serde_json::json!({"page": "a.html", "files": [file("a.html", 1), file("A.HTML", 1)]}),
            serde_json::json!({"page": "a.html", "files": [{"path": "a.html", "size": 1, "hash": "xyz"}]}),
            serde_json::json!({"page": "a.html", "files": [file("a.html", 1)], "extra": 1}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
        let many: Vec<_> = (0..5)
            .map(|i| file(&format!("f{i}.bin"), MAX_FILE))
            .chain([file("a.html", 1)])
            .collect();
        assert!(parse(serde_json::json!({"page": "a.html", "files": many})).is_err());
    }

    #[test]
    fn page_paths_allow_web_names_but_stay_inside_the_resource() {
        for path in [
            "ui/dist/assets/Gilroy/Gilroy-Black.woff2",
            "html/My Image (1).PNG",
            "index.html",
        ] {
            assert!(check_path(path).is_ok(), "{path}");
        }
        for path in [
            "../index.html",
            "/index.html",
            "a//b.css",
            "a\\b.css",
            "c:/x.css",
            "@other/x.js",
            "ui/*.css",
            "ui/NUL.txt",
            "ui/a.",
        ] {
            assert!(check_path(path).is_err(), "{path}");
        }
    }

    #[test]
    fn page_paths_say_what_is_wrong() {
        for (path, c) in [
            ("ui/a\"b.js", '"'),
            ("ui/a<b.js", '<'),
            ("ui/a>b.js", '>'),
            ("ui/a|b.js", '|'),
            ("ui/a\tb.js", '\t'),
        ] {
            assert_eq!(
                check_path(path),
                Err(PathProblem::Character(path.into(), c))
            );
        }
        assert_eq!(
            check_path("ui/x?.js"),
            Err(PathProblem::Wildcard("ui/x?.js".into()))
        );
        assert_eq!(
            check_path("ui/old /a.js"),
            Err(PathProblem::TrailingDot("ui/old /a.js".into()))
        );
        assert_eq!(
            check_path("ui/com9.png"),
            Err(PathProblem::Device("ui/com9.png".into()))
        );
        assert_eq!(
            check_path(&"a".repeat(193)),
            Err(PathProblem::TooLong("a".repeat(193)))
        );
        for path in [
            "ui/com0.png",
            "ui/console.js",
            "ui/a b/c.d.png",
            "ui/lpt10.js",
        ] {
            assert!(check_path(path).is_ok(), "{path}");
        }
    }

    #[test]
    fn globs_match_within_and_across_folders() {
        assert!(glob(
            "ui/dist/assets/**.png",
            "ui/dist/assets/weapons/ak.png"
        ));
        assert!(glob("ui/dist/assets/**.png", "ui/dist/assets/ak.png"));
        assert!(!glob("ui/dist/assets/**.png", "ui/dist/app.js"));
        assert!(glob("ui/*.css", "ui/root.css"));
        assert!(!glob("ui/*.css", "ui/hud/main.css"));
        assert!(glob("ui/**/*", "ui/hud/main.css"));
        assert!(glob("ui/**/*.css", "ui/root.css"));
        assert!(glob("ui/**/*.css", "ui/a/b/root.css"));
        assert!(glob("html/**", "html/a/b.js"));
        assert!(glob("index.html", "index.html") && !glob("index.html", "index.htm"));
        assert!(is_glob("ui/**") && !is_glob("ui/index.html"));
    }

    #[test]
    fn content_types_follow_the_extension() {
        assert_eq!(mime("ui/index.HTML"), "text/html");
        assert_eq!(mime("a/b.woff2"), "font/woff2");
        assert_eq!(mime("a.b/c"), "application/octet-stream");
    }

    #[test]
    fn sites_are_https_hosts_on_the_web_and_nothing_else() {
        for (written, kept) in [
            ("https://cdn.jsdelivr.net", "https://cdn.jsdelivr.net"),
            (
                "HTTPS://Fonts.GoogleAPIs.com/",
                "https://fonts.googleapis.com",
            ),
            ("https://*.example.com", "https://*.example.com"),
            (
                "https://api.example.com:8443",
                "https://api.example.com:8443",
            ),
            ("https://api.example.com:443", "https://api.example.com"),
        ] {
            assert_eq!(check_site(written).as_deref(), Ok(kept), "{written}");
        }
        for refused in [
            "cdn.jsdelivr.net",
            "http://cdn.jsdelivr.net",
            "wss://chat.example.com",
            "https://cdn.jsdelivr.net/npm/x",
            "https://127.0.0.1",
            "https://localhost",
            "https://printer.local",
            "https://example",
            "https://*",
            "https://user@example.com",
            "https://example.com:0",
            "https://exa_mple.com",
        ] {
            assert!(check_site(refused).is_err(), "{refused}");
        }
        assert!(site_allows(
            "https://cdn.example.com",
            "CDN.example.com",
            443
        ));
        assert!(!site_allows(
            "https://cdn.example.com",
            "cdn.example.com",
            8443
        ));
        assert!(!site_allows(
            "https://cdn.example.com",
            "evil-cdn.example.com",
            443
        ));
        assert!(site_allows("https://*.example.com", "a.b.example.com", 443));
        assert!(site_allows("https://*.example.com", "example.com", 443));
        assert!(!site_allows("https://*.example.com", "badexample.com", 443));
        assert!(site_allows(
            "https://x.example.com:8443",
            "x.example.com",
            8443
        ));

        // An index carries them, and one that does not hold refuses the index.
        let mut index = UiIndex::build("a.html", &files(&[("a.html", b"<html></html>")])).unwrap();
        let plain = index.encode().unwrap();
        assert!(!String::from_utf8_lossy(&plain).contains("sites"));
        index.sites = vec!["https://cdn.example.com".into()];
        assert_eq!(UiIndex::parse(&index.encode().unwrap()).unwrap(), index);
        index.sites = vec!["http://cdn.example.com".into()];
        assert!(UiIndex::parse(&index.encode().unwrap()).is_err());
        index.sites = vec!["https://CDN.example.com".into()];
        assert!(UiIndex::parse(&index.encode().unwrap()).is_err());
    }
}
