// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! Where a download may come from.

/// Where the portal keeps its files: hosts that end so. What comes from there still has to match the
/// signed manifest.
const HOSTS: [&str; 2] = [".romevi.net", ".r2.cloudflarestorage.com"];
const HTTPS_PORT: u16 = 443;
const HTTP_PORT: u16 = 80;

/// An address, taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Address {
    /// None for one that is not plain: a name before the host, a backslash, a space, a line's end.
    pub fn parse(url: &str) -> Option<Self> {
        let plain = |byte: u8| byte.is_ascii_graphic() && byte != b'\\';
        let (scheme, rest) = url.split_once("://").filter(|_| url.bytes().all(plain))?;
        let secure = match scheme {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let (place, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let (host, port) = match place.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (place, if secure { HTTPS_PORT } else { HTTP_PORT }),
        };
        let named = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-');
        (!host.is_empty() && host.bytes().all(named)).then(|| Self {
            secure,
            host: host.to_ascii_lowercase(),
            port,
            path: if path.is_empty() { "/" } else { path }.to_owned(),
        })
    }

    /// `link` as the portal gives one: whole, or a path on this address's host.
    pub fn join(&self, link: &str) -> Option<Self> {
        if link.starts_with('/') && !link.starts_with("//") {
            let scheme = if self.secure { "https" } else { "http" };
            return Self::parse(&format!("{scheme}://{}:{}{link}", self.host, self.port));
        }
        Self::parse(link)
    }
}

/// Whether `address` may be asked, when the portal is at `portal`: the portal itself, and over HTTPS
/// the places it keeps its files.
pub fn allowed(address: &Address, portal: &Address) -> bool {
    let place = |of: &Address| (of.secure, of.host.clone(), of.port);
    let files = address.secure
        && portal.secure
        && address.port == HTTPS_PORT
        && HOSTS.iter().any(|end| address.host.ends_with(end));
    place(address) == place(portal) || files
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTAL: &str = "https://api.romevi.net";

    fn address(url: &str) -> Address {
        Address::parse(url).unwrap_or_else(|| panic!("{url}"))
    }

    #[test]
    fn only_the_portal_and_its_files_are_asked() {
        let portal = address(PORTAL);
        for url in [
            "https://api.romevi.net/api/v1/downloads/mod",
            "https://files.romevi.net/mod.zip",
            "https://0123.r2.cloudflarestorage.com/romevi/mod.zip?X-Amz-Signature=ab",
        ] {
            assert!(allowed(&address(url), &portal), "{url}");
        }
        for url in [
            "http://api.romevi.net/",
            "http://0123.r2.cloudflarestorage.com/",
            "https://romevi.net.example.com/",
            "https://evilromevi.net/",
            "https://0123.r2.cloudflarestorage.com.example.com/",
            "https://api.romevi.net:8443/",
            "http://127.0.0.1/",
        ] {
            assert!(!allowed(&address(url), &portal), "{url}");
        }
        // A stand-in feed on this PC leads nowhere else.
        let stand_in = address("http://127.0.0.1:8099");
        for (url, may) in [
            ("http://127.0.0.1:8099/mod.zip", true),
            ("http://127.0.0.1:8100/mod.zip", false),
            ("https://files.romevi.net/mod.zip", false),
        ] {
            assert_eq!(allowed(&address(url), &stand_in), may, "{url}");
        }
    }

    #[test]
    fn an_address_that_could_be_read_two_ways_is_none() {
        for url in [
            "https://api.romevi.net@example.com/",
            "https://api.romevi.net\\.example.com/",
            "https:///path",
            "https://api.romevi.net:x/",
            "ftp://api.romevi.net/",
            "https://api.romevi.net/a b",
            "https://api.romevi.net/\r\nHost: example.com",
            "api.romevi.net",
        ] {
            assert_eq!(Address::parse(url), None, "{url}");
        }
        let portal = address(PORTAL);
        assert_eq!(portal.join("//example.com/a"), None);
        let joined = portal.join("/api/v1/downloads/mod").unwrap();
        assert_eq!((joined.host.as_str(), joined.port), ("api.romevi.net", 443));
    }
}
