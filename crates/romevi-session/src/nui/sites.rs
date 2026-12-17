// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The sites on the web a page may reach (`ui_sites`): which are allowed and what each lets
//! a page reach.

/// The longest label of a host name (RFC 1035).
const MAX_LABEL: usize = 63;
/// The longest host name (RFC 1035).
const MAX_HOST: usize = 253;
/// HTTPS's port, left out of a site's text.
const HTTPS_PORT: u16 = 443;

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
