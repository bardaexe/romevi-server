// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A page's file paths: which are allowed, the manifest's patterns over them, and the
//! content type each file is served with.

use crate::resource::{PathProblem, check_not_read, is_device};

/// The longest path of a page's file.
const MAX_PATH: usize = 192;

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
    check_not_read(path)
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
