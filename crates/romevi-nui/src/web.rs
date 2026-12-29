// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What a page may load, decided here, and what it is answered. Nothing is served over a
//! socket: the engine asks the host about every request before it makes it, and the host
//! answers a page's own files itself, from the game ([`crate::ipc::FromHost::Read`]).
//!
//! Each page is a site of its own, `https://<resource>.<server>/`: its storage (local
//! storage, cookies, IndexedDB) is its own for each server and each resource, its script runs
//! on a thread of its own, and no page can reach another's. The pages sit in frames of one
//! holder, `https://frames.romevi/`. Every other address is refused, but for the sites a page
//! lists (`ui_sites`), over https, and the engine's own (`data:`, `blob:`, `about:`).
//!
//! A page's calls (`Nui.call(name, data)`) go, through the bridge every page is given, to its
//! own address with its secret, which no other page has.
use romevi_session::nui;
use serde_json::Value;
use std::collections::BTreeMap;

const BRIDGE: &str = include_str!("../assets/bridge.js");
/// What makes input and the wheel smooth, in every page and in the player's overlay.
pub const SMOOTH: &str = include_str!("../assets/smooth.js");
pub const ROOT: &str = include_str!("../assets/root.html");
/// The frame holder's address.
pub const ROOT_URL: &str = "https://frames.romevi/";
const ROOT_HOST: &str = "frames.romevi";
/// The room left in a packet for the callback's wrapping around its body.
const CALLBACK_WRAPPING: usize = 1024;
/// The largest callback body: what one packet to the server carries, less its wrapping.
const MAX_BODY: usize = romevi_session::packet::MAX_PACKET - CALLBACK_WRAPPING;
/// The port of an https address that names none.
pub(crate) const HTTPS_PORT: u16 = 443;
/// The longest label of an address (RFC 1035): a resource's name or a server's.
const MAX_LABEL: usize = 63;
/// The bytes of a page's secret, before it is written as hex.
const SECRET_BYTES: usize = 16;
/// HTTP's "OK".
const STATUS_OK: u16 = 200;
/// HTTP's "Bad Request".
const STATUS_BAD_REQUEST: u16 = 400;
/// HTTP's "Forbidden".
const STATUS_FORBIDDEN: u16 = 403;
/// HTTP's "Not Found".
const STATUS_NOT_FOUND: u16 = 404;
/// HTTP's "Method Not Allowed".
const STATUS_METHOD_NOT_ALLOWED: u16 = 405;
/// HTTP's "Content Too Large".
const STATUS_TOO_LARGE: u16 = 413;

/// What to do with a request.
#[derive(Debug, PartialEq)]
pub enum Route {
    /// The engine's own (`data:`, `blob:`, `about:`): it needs no network.
    Engine,
    /// A site a page listed: the engine fetches it.
    Web,
    /// Not to be fetched at all: the page sees a network error.
    Blocked,
    /// The frame holder.
    Root,
    /// A file of `resource`'s page, which the game reads.
    File { resource: String, path: String },
    /// `resource`'s page called `name`.
    Callback {
        resource: String,
        name: String,
        body: Value,
    },
    /// Answered with this status and reason.
    Refused { status: u16, why: &'static str },
}

/// An answer the host gives a page.
#[derive(Debug, PartialEq)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn new(status: u16, mime: &str, body: Vec<u8>) -> Self {
        Self {
            status,
            headers: vec![
                ("content-type", mime.to_owned()),
                ("cache-control", "no-store".to_owned()),
                ("x-content-type-options", "nosniff".to_owned()),
            ],
            body,
        }
    }

    pub fn text(status: u16, text: &str) -> Self {
        Self::new(status, "text/plain", text.as_bytes().to_vec())
    }

    pub fn json(status: u16, body: &Value) -> Self {
        Self::new(
            status,
            "application/json",
            serde_json::to_vec(body).unwrap_or_else(|_| b"null".to_vec()),
        )
    }
}

struct Shown {
    resource: String,
    token: String,
    sites: Vec<String>,
}

/// The pages shown, by their address: those over the screen, or the one of a view (a page drawn
/// into the world), whose `Nui.dui` is its number.
#[derive(Default)]
pub struct Pages {
    hosts: BTreeMap<String, Shown>,
    /// The view's number; `None` for the screen's pages.
    dui: Option<u32>,
}

/// A request's address, in parts.
pub(crate) struct Address<'a> {
    pub(crate) scheme: &'a str,
    pub(crate) host: &'a str,
    pub(crate) port: Option<u16>,
    pub(crate) path: &'a str,
}

pub(crate) fn parse(url: &str) -> Option<Address<'_>> {
    let (scheme, rest) = url.split_once("://")?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, rest) = rest.split_at(end);
    if authority.contains('@') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse().ok()?)),
        None => (authority, None),
    };
    let path = rest.split(['?', '#']).next().unwrap_or_default();
    Some(Address {
        scheme,
        host,
        port,
        path: if path.is_empty() { "/" } else { path },
    })
}

/// A resource's name or a server's, as an address label.
fn label(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_LABEL
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

impl Pages {
    /// The page of view `dui` (its `Nui.dui`).
    pub fn for_view(dui: u32) -> Self {
        Self {
            hosts: BTreeMap::new(),
            dui: Some(dui),
        }
    }

    /// Show `resource`'s page from `server` (a label: letters first, then letters and
    /// digits), reaching `sites`. Its address, and the secret its callbacks carry.
    pub fn add(
        &mut self,
        resource: &str,
        server: &str,
        sites: &[String],
    ) -> Option<(String, String)> {
        if !label(resource)
            || !label(server)
            || !server.starts_with(|c: char| c.is_ascii_lowercase())
            || server.contains(['_', '-'])
        {
            return None;
        }
        self.remove(resource);
        let mut secret = [0u8; SECRET_BYTES];
        getrandom::fill(&mut secret).ok()?;
        let token = hex::encode(secret);
        let host = format!("{resource}.{server}");
        self.hosts.insert(
            host.clone(),
            Shown {
                resource: resource.to_owned(),
                token: token.clone(),
                sites: sites
                    .iter()
                    .filter(|site| nui::check_site(site).as_deref() == Ok(site.as_str()))
                    .cloned()
                    .collect(),
            },
        );
        Some((format!("https://{host}/"), token))
    }

    pub fn remove(&mut self, resource: &str) {
        self.hosts.retain(|_, shown| shown.resource != resource);
    }

    /// Whether any page lists a site (the host then needs the network).
    pub fn reach_the_web(&self) -> bool {
        self.hosts.values().any(|shown| !shown.sites.is_empty())
    }

    fn site_listed(&self, host: &str, port: u16) -> bool {
        self.hosts
            .values()
            .flat_map(|shown| &shown.sites)
            .any(|site| nui::site_allows(site, host, port))
    }

    /// What to do with a request. `top` is a request for the holder's own document (the
    /// view's top: only the holder may be there); `header` gives a request header by name.
    pub fn route(
        &self,
        method: &str,
        url: &str,
        top: bool,
        header: impl Fn(&str) -> Option<String>,
    ) -> Route {
        let lower = url.to_ascii_lowercase();
        if ["data:", "blob:", "about:"]
            .iter()
            .any(|scheme| lower.starts_with(scheme))
        {
            return if top { Route::Blocked } else { Route::Engine };
        }
        let Some(address) = parse(url) else {
            return Route::Blocked;
        };
        let scheme = address.scheme.to_ascii_lowercase();
        let host = address.host.to_ascii_lowercase();
        if !matches!(scheme.as_str(), "https" | "wss") {
            return Route::Blocked;
        }
        let port = address.port.unwrap_or(HTTPS_PORT);
        if top {
            return if host == ROOT_HOST && port == HTTPS_PORT {
                Route::Root
            } else {
                Route::Blocked
            };
        }
        let ours = host == ROOT_HOST || self.hosts.contains_key(&host);
        if !ours {
            return if self.site_listed(&host, port) {
                Route::Web
            } else {
                Route::Blocked
            };
        }
        if scheme != "https" || port != HTTPS_PORT {
            return Route::Blocked;
        }
        let Some(path) = decode(address.path) else {
            return Route::Refused {
                status: STATUS_BAD_REQUEST,
                why: "bad path",
            };
        };
        let path = path.trim_start_matches('/');
        let Some(shown) = self.hosts.get(&host) else {
            // The holder serves nothing but itself.
            return Route::Refused {
                status: STATUS_NOT_FOUND,
                why: "not found",
            };
        };
        page_route(shown, method, path, header)
    }
}

/// What to do with a request for a page's own address, once its path is read: a file, a
/// callback, or a refusal.
fn page_route(
    shown: &Shown,
    method: &str,
    path: &str,
    header: impl Fn(&str) -> Option<String>,
) -> Route {
    match method {
        "GET" | "HEAD" if path.starts_with("__nui/") => Route::Refused {
            status: STATUS_NOT_FOUND,
            why: "not found",
        },
        "GET" | "HEAD" => Route::File {
            resource: shown.resource.clone(),
            path: path.to_owned(),
        },
        "POST" => callback_route(shown, path, header),
        // A preflight: another site asking to call this page's resource.
        "OPTIONS" => Route::Refused {
            status: STATUS_FORBIDDEN,
            why: "forbidden",
        },
        _ => Route::Refused {
            status: STATUS_METHOD_NOT_ALLOWED,
            why: "method not allowed",
        },
    }
}

/// A page's call: its name, its secret checked, and its body read.
fn callback_route(shown: &Shown, path: &str, header: impl Fn(&str) -> Option<String>) -> Route {
    let Some(name) = path.strip_prefix("__nui/callback/") else {
        return Route::Refused {
            status: STATUS_NOT_FOUND,
            why: "not a callback",
        };
    };
    if header("x-nui-token").as_deref() != Some(shown.token.as_str()) {
        return Route::Refused {
            status: STATUS_FORBIDDEN,
            why: "forbidden",
        };
    }
    let body = match header("x-nui-body") {
        None => Value::Null,
        Some(encoded) => match decode(&encoded) {
            Some(body) if body.len() <= MAX_BODY => body_value(&body),
            Some(_) => {
                return Route::Refused {
                    status: STATUS_TOO_LARGE,
                    why: "too large",
                };
            }
            None => {
                return Route::Refused {
                    status: STATUS_BAD_REQUEST,
                    why: "bad body",
                };
            }
        },
    };
    Route::Callback {
        resource: shown.resource.clone(),
        name: name.to_owned(),
        body,
    }
}

impl Pages {
    /// Whether a frame may go to `url`: a page, a site a page lists, or nowhere (`about:`).
    pub fn may_navigate(&self, url: &str) -> bool {
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("about:") {
            return true;
        }
        let Some(address) = parse(url) else {
            return false;
        };
        let host = address.host.to_ascii_lowercase();
        address.scheme.eq_ignore_ascii_case("https")
            && (host == ROOT_HOST
                || self.hosts.contains_key(&host)
                || self.site_listed(&host, address.port.unwrap_or(HTTPS_PORT)))
    }

    /// Whether a request sent on to another address by a site ([`Route::Web`]) may go there.
    /// The engine names only the address first asked for, so the new one cannot be checked
    /// here. A request of one of our own pages (`referrer`) is checked by the engine against
    /// the page's policy; one from inside a site's own frame has none, and is refused.
    pub fn may_be_sent_on(&self, referrer: Option<&str>) -> bool {
        referrer
            .and_then(parse)
            .is_some_and(|from| self.hosts.contains_key(&from.host.to_ascii_lowercase()))
    }

    /// The answer to a file of `resource`'s page: its bytes as the game read them (`None`:
    /// no such file). HTML gets the bridge first, and the page's limits on what it loads.
    pub fn file(&self, resource: &str, path: &str, bytes: Option<Vec<u8>>) -> Answer {
        let Some(bytes) = bytes else {
            return Answer::text(STATUS_NOT_FOUND, "not a file of this page");
        };
        let Some(shown) = self.hosts.values().find(|shown| shown.resource == resource) else {
            return Answer::text(STATUS_NOT_FOUND, "not a file of this page");
        };
        let mime = nui::mime(path);
        let mut answer = if mime == "text/html" {
            Answer::new(
                STATUS_OK,
                "text/html; charset=utf-8",
                prepare(resource, &shown.token, self.dui, &bytes),
            )
        } else {
            Answer::new(STATUS_OK, mime, bytes)
        };
        // On every file, not the HTML alone: a worker's limits are those of its own script.
        answer
            .headers
            .push(("content-security-policy", policy(&shown.sites)));
        answer
    }
}

/// What a page may load (enforced by the engine, on top of the host's own refusals): its own
/// files, data, and its sites. Inline script and `eval` are allowed: many pages use them.
fn policy(sites: &[String]) -> String {
    let mut sources = String::from("'self' 'unsafe-inline' 'unsafe-eval' data: blob:");
    for site in sites {
        let rest = site.trim_start_matches("https://");
        // `*.host` in a policy is the names under it only; a site is the name too.
        let mut hosts = vec![rest.to_owned()];
        if let Some(name) = rest.strip_prefix("*.") {
            hosts.push(name.to_owned());
        }
        for host in hosts {
            sources.push_str(&format!(" https://{host} wss://{host}"));
        }
    }
    format!("default-src {sources}; form-action 'none'; base-uri 'self'")
}

/// A page's HTML as the engine gets it: the bridge first (with the view's number when it is a
/// page drawn into the world).
fn prepare(resource: &str, token: &str, dui: Option<u32>, html: &[u8]) -> Vec<u8> {
    let html = String::from_utf8_lossy(html);
    let quote = |text: &str| serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    let bridge = format!(
        "<script>{}\n{SMOOTH}</script>",
        BRIDGE
            .replace("__RESOURCE__", &quote(resource))
            .replace("__TOKEN__", &quote(token))
            .replace("__CONSOLE__", &crate::console::everything().to_string())
            .replace(
                "__DUI__",
                &dui.map_or_else(|| "null".to_owned(), |n| n.to_string())
            )
    );
    // After <head> when there is one, so the page's own scripts find the bridge in place.
    let lower = html.to_ascii_lowercase();
    let at = lower
        .find("<head")
        .and_then(|head| lower[head..].find('>').map(|end| head + end + 1))
        .or_else(|| {
            lower
                .find("<html")
                .and_then(|tag| lower[tag..].find('>').map(|end| tag + end + 1))
        })
        .unwrap_or(0);
    let at = if lower.is_char_boundary(at) && lower.len() == html.len() {
        at
    } else {
        0
    };
    format!("{}{bridge}{}", &html[..at], &html[at..]).into_bytes()
}

/// A call's body is JSON; anything else is a string.
fn body_value(body: &str) -> Value {
    if body.is_empty() {
        return Value::Null;
    }
    serde_json::from_str(body).unwrap_or_else(|_| Value::String(body.to_owned()))
}

/// `%20` and the like back to text. `None`: not text.
pub(crate) fn decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            output.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok()
}

/// A path as an address writes it.
pub fn encode_path(path: &str) -> String {
    let mut output = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'-' | b'_' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn a_page_gets_its_own_files_and_the_sites_it_lists_and_nothing_else() {
        let mut pages = Pages::default();
        let (url, _) = pages
            .add(
                "hud",
                "s0123456789abcdef",
                &["https://cdn.example.com".into()],
            )
            .unwrap();
        assert_eq!(url, "https://hud.s0123456789abcdef/");
        pages.add("chat", "s0123456789abcdef", &[]).unwrap();
        let get = |url: &str| pages.route("GET", url, false, none);
        assert_eq!(
            get("https://hud.s0123456789abcdef/ui/My%20Font.woff2?v=1#x"),
            Route::File {
                resource: "hud".into(),
                path: "ui/My Font.woff2".into()
            }
        );
        assert!(matches!(
            get("https://chat.s0123456789abcdef/__nui/jquery.js"),
            Route::Refused { status: 404, .. }
        ));
        assert_eq!(get("https://cdn.example.com/lib.js"), Route::Web);
        assert_eq!(get("wss://cdn.example.com/socket"), Route::Web);
        for blocked in [
            "https://cdn.example.com:8443/lib.js",
            "http://cdn.example.com/lib.js",
            "https://evil.example.com/",
            "https://hud.s0123456789abcdef:8443/ui/a.js",
            "http://hud.s0123456789abcdef/ui/a.js",
            "file:///C:/Windows/win.ini",
            "https://127.0.0.1/",
            "https://user@cdn.example.com/",
            "ftp://cdn.example.com/",
            // Another server's page, or one not shown.
            "https://hud.sffffffffffffffff/ui/index.html",
        ] {
            assert_eq!(get(blocked), Route::Blocked, "{blocked}");
        }
        assert_eq!(get("data:text/plain,hi"), Route::Engine);
        assert_eq!(get("blob:https://hud.s0123456789abcdef/1"), Route::Engine);
        // The view's top is the holder's, and only the holder's.
        assert_eq!(pages.route("GET", ROOT_URL, true, none), Route::Root);
        for elsewhere in [
            "https://hud.s0123456789abcdef/",
            "https://cdn.example.com/",
            "data:text/html,x",
        ] {
            assert_eq!(pages.route("GET", elsewhere, true, none), Route::Blocked);
        }
        assert!(matches!(
            get("https://frames.romevi/anything"),
            Route::Refused { status: 404, .. }
        ));
        assert!(matches!(
            get("https://hud.s0123456789abcdef/ui/%zz"),
            Route::Refused { status: 400, .. }
        ));
        assert!(pages.reach_the_web());
        pages.remove("hud");
        assert_eq!(
            pages.route("GET", "https://cdn.example.com/lib.js", false, none),
            Route::Blocked
        );
        assert!(!pages.reach_the_web());
        assert!(pages.may_navigate("about:blank"));
        assert!(pages.may_navigate("https://chat.s0123456789abcdef/x.html"));
        assert!(!pages.may_navigate("https://cdn.example.com/"));
        assert!(!pages.may_navigate("javascript:alert(1)"));
        // Names that are not labels are not shown.
        assert!(pages.add("Hud", "s1", &[]).is_none());
        assert!(pages.add("hud", "1abc", &[]).is_none());
        assert!(pages.add("hud", "s-1", &[]).is_none());
    }

    #[test]
    fn a_callback_needs_its_pages_secret_and_carries_its_body() {
        let mut pages = Pages::default();
        let (_, token) = pages.add("shop", "sabc", &[]).unwrap();
        let (_, other) = pages.add("chat", "sabc", &[]).unwrap();
        let call = |token: Option<&str>, body: Option<&str>| {
            let (token, body) = (token.map(str::to_owned), body.map(str::to_owned));
            pages.route(
                "POST",
                "https://shop.sabc/__nui/callback/shop/buy",
                false,
                |name| match name {
                    "x-nui-token" => token.clone(),
                    "x-nui-body" => body.clone(),
                    _ => None,
                },
            )
        };
        assert_eq!(
            call(Some(&token), Some("%7B%22item%22%3A%22medkit%22%7D")),
            Route::Callback {
                resource: "shop".into(),
                name: "shop/buy".into(),
                body: serde_json::json!({"item": "medkit"})
            }
        );
        // What is not JSON arrives as text; no body is null.
        assert!(matches!(
            call(Some(&token), Some("plain%20words")),
            Route::Callback { body: Value::String(text), .. } if text == "plain words"
        ));
        assert!(matches!(
            call(Some(&token), None),
            Route::Callback {
                body: Value::Null,
                ..
            }
        ));
        // Without the secret, or with another page's: refused, never forwarded.
        for wrong in [None, Some("guess"), Some(other.as_str())] {
            assert!(matches!(
                call(wrong, None),
                Route::Refused { status: 403, .. }
            ));
        }
        assert!(matches!(
            pages.route(
                "OPTIONS",
                "https://shop.sabc/__nui/callback/buy",
                false,
                none
            ),
            Route::Refused { status: 403, .. }
        ));
        assert!(matches!(
            pages.route("DELETE", "https://shop.sabc/ui/index.html", false, none),
            Route::Refused { status: 405, .. }
        ));
    }

    #[test]
    fn a_site_sends_on_only_what_a_page_of_ours_asked_for() {
        let mut pages = Pages::default();
        pages
            .add("hud", "sabc", &["https://cdn.example.com".into()])
            .unwrap();
        // The engine checks these against the page's own policy, at the new address.
        assert!(pages.may_be_sent_on(Some("https://hud.sabc/")));
        // From inside a site's frame, or from who knows where: nothing checks the new address.
        assert!(!pages.may_be_sent_on(Some("https://cdn.example.com/")));
        assert!(!pages.may_be_sent_on(Some("https://hud.sabc.example.com/")));
        assert!(!pages.may_be_sent_on(None));
    }

    #[test]
    fn a_workers_script_carries_the_pages_limits() {
        let mut pages = Pages::default();
        pages.add("hud", "sabc", &[]).unwrap();
        let script = pages.file("hud", "ui/worker.js", Some(b"1".to_vec()));
        assert_eq!(script.body, b"1");
        assert!(script.headers.iter().any(|(name, policy)| {
            *name == "content-security-policy" && policy.starts_with("default-src 'self'")
        }));
    }

    #[test]
    fn a_pages_html_gets_the_bridge_and_its_limits() {
        let mut pages = Pages::default();
        let (_, token) = pages
            .add("hud", "sabc", &["https://*.example.com".into()])
            .unwrap();
        let html = b"<!doctype html><html><head><title>x</title></head><body></body></html>";
        let answer = pages.file("hud", "ui/index.html", Some(html.to_vec()));
        let text = String::from_utf8(answer.body).unwrap();
        let head = text.find("<head>").unwrap();
        assert!(text[head..].starts_with("<head><script>"));
        assert!(text.contains("var resource = \"hud\"") && text.contains(&token));
        assert!(!text.contains("GetParentResourceName") && !text.contains("invokeNative"));
        assert!(text.contains("dui = null") && !text.contains("__DUI__"));
        assert!(!text.contains("__CONSOLE__"));
        let policy = answer
            .headers
            .iter()
            .find(|(name, _)| *name == "content-security-policy")
            .map(|(_, value)| value.clone())
            .unwrap();
        assert!(policy.contains("https://*.example.com") && policy.contains("wss://example.com"));
        assert!(policy.starts_with("default-src 'self'"));
        let font = pages.file("hud", "ui/a.woff2", Some(vec![0, 1, 2, 255]));
        assert_eq!(
            (font.status, font.body.as_slice()),
            (200, &[0u8, 1, 2, 255][..])
        );
        assert_eq!(pages.file("hud", "ui/missing.css", None).status, 404);
        assert_eq!(encode_path("ui/My Font.woff2"), "ui/My%20Font.woff2");
        // A view's page is told its number.
        let mut view = Pages::for_view(7);
        view.add("hud", "sabc", &[]).unwrap();
        let answer = view.file("hud", "ui/screen.html", Some(html.to_vec()));
        assert!(String::from_utf8(answer.body).unwrap().contains("dui = 7"));
    }
}
