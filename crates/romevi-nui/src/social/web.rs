// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the overlay's page may load, and what it is answered: a table of its own beside the
//! servers' pages' (`crate::web`), which it shares nothing with. One page, `https://social.romevi/`,
//! whose files and calls the launcher answers, messages among them; the portal's pictures on the
//! web; nothing else.

use crate::web::{Address, Answer, HTTPS_PORT, decode, parse};
use romevi_session::nui;
use serde_json::Value;

/// The page's address.
pub const URL: &str = "https://social.romevi/";
const HOST: &str = "social.romevi";
/// The portal, and the only part of it the page loads from: public pictures.
const PORTAL_HOST: &str = "portal.romevi.net";
const PICTURES_PATH: &str = "/api/v1/public/";
/// The file asked of the launcher for the page's own address.
const INDEX: &str = "index.html";
/// The header a call's arguments come in, as JSON, URI-encoded: the engine shows the host no
/// request's body.
pub const ARGUMENTS: &str = "x-social-arguments";
/// The most a call's arguments take, decoded.
const MAX_ARGUMENTS: usize = 1024 * 1024;
/// The longest name of a call.
const MAX_NAME: usize = 64;

/// HTTP's statuses the page is answered with.
const OK: u16 = 200;
const BAD_REQUEST: u16 = 400;
const NOT_FOUND: u16 = 404;
const METHOD_NOT_ALLOWED: u16 = 405;
const TOO_LARGE: u16 = 413;
/// The launcher's function ended with an error, which is the answer's body.
const CALL_FAILED: u16 = 422;

/// What the page may load, enforced by the engine on top of the host's own refusals: its own
/// files and no other script, the portal's pictures. It frames nothing and is framed by
/// nothing.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
    font-src 'self' data:; img-src 'self' data: blob: https://portal.romevi.net; \
    media-src 'self' data: blob:; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-src 'none'; object-src 'none'; \
    frame-ancestors 'none'";

/// What to do with a request of the overlay's page.
#[derive(Debug, PartialEq)]
pub enum Route {
    /// The engine's own (`data:`, `blob:`, `about:`): it needs no network.
    Engine,
    /// A picture: the engine fetches it.
    Web,
    /// Not to be fetched at all: the page sees a network error.
    Blocked,
    /// A file of the page, which the launcher gives.
    File { path: String },
    /// The launcher's function `name`.
    Call { name: String, args: Value },
    /// Told when the launcher's state changed after change `after`.
    Events { after: u64 },
    /// The page draws for the open overlay now (or for the closed one).
    Shown { open: bool },
    /// The player wants the open overlay compact, or full.
    Compact { compact: bool },
    /// The page closes the overlay.
    Close,
    /// Answered with this status and reason.
    Refused { status: u16, why: &'static str },
}

fn refused(status: u16, why: &'static str) -> Route {
    Route::Refused { status, why }
}

/// What to do with a request. `top` is one for the view's own document; `redirected` one another
/// address sent on: the engine names the address first asked for, so where it goes cannot be
/// checked. `header` gives a request header by name.
pub fn route(
    method: &str,
    url: &str,
    (top, redirected): (bool, bool),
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
    if redirected || address.port.unwrap_or(HTTPS_PORT) != HTTPS_PORT {
        return Route::Blocked;
    }
    if host == HOST && scheme == "https" {
        if top && address.path != "/" {
            return Route::Blocked;
        }
        return own_route(method, url, &address, header);
    }
    if !top && is_picture(method, &scheme, &host, address.path) {
        Route::Web
    } else {
        Route::Blocked
    }
}

/// Whether a request is for one of the portal's public pictures. A path that climbs or hides a
/// slash is none, so nothing else of the portal is reached through it.
fn is_picture(method: &str, scheme: &str, host: &str, path: &str) -> bool {
    let climbs = decode(path).is_none_or(|path| {
        path.split(['/', '\\'])
            .any(|part| matches!(part, "." | ".."))
    });
    host == PORTAL_HOST
        && scheme == "https"
        && matches!(method, "GET" | "HEAD")
        && path.starts_with(PICTURES_PATH)
        && !climbs
}

/// What to do with a request for the page's own address.
fn own_route(
    method: &str,
    url: &str,
    address: &Address<'_>,
    header: impl Fn(&str) -> Option<String>,
) -> Route {
    let Some(path) = decode(address.path) else {
        return refused(BAD_REQUEST, "bad path");
    };
    let path = path.trim_start_matches('/');
    let first = path.split('/').next().unwrap_or_default();
    match (method, first) {
        ("POST", "api" | "host") => match arguments(&header) {
            Ok(args) => call_route(path, args),
            Err(refusal) => refusal,
        },
        ("GET", "events") if path == "events" => after(url).map_or_else(
            || refused(BAD_REQUEST, "bad count"),
            |after| Route::Events { after },
        ),
        ("GET" | "HEAD", "api" | "host" | "events") => refused(NOT_FOUND, "not found"),
        ("GET" | "HEAD", _) => Route::File {
            path: if path.is_empty() { INDEX } else { path }.to_owned(),
        },
        _ => refused(METHOD_NOT_ALLOWED, "method not allowed"),
    }
}

/// A call: of the launcher (`api/<name>`), or of the host itself (`host/shown`, `host/compact`,
/// `host/close`).
fn call_route(path: &str, args: Value) -> Route {
    match path {
        "host/close" => return Route::Close,
        "host/shown" => return either(&args, |open| Route::Shown { open }),
        "host/compact" => return either(&args, |compact| Route::Compact { compact }),
        _ => {}
    }
    let name = path.strip_prefix("api/").filter(|name| {
        !name.is_empty()
            && name.len() <= MAX_NAME
            && name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    });
    match name {
        Some(name) => Route::Call {
            name: name.to_owned(),
            args,
        },
        None => refused(NOT_FOUND, "no such call"),
    }
}

/// What a call that takes true or false asks for.
fn either(args: &Value, route: impl FnOnce(bool) -> Route) -> Route {
    args.as_bool()
        .map_or_else(|| refused(BAD_REQUEST, "true or false"), route)
}

/// A call's arguments, from its header; `null` without one.
fn arguments(header: &impl Fn(&str) -> Option<String>) -> Result<Value, Route> {
    let Some(encoded) = header(ARGUMENTS) else {
        return Ok(Value::Null);
    };
    let text = decode(&encoded).ok_or_else(|| refused(BAD_REQUEST, "bad arguments"))?;
    if text.len() > MAX_ARGUMENTS {
        return Err(refused(TOO_LARGE, "too large"));
    }
    serde_json::from_str(&text).map_err(|_| refused(BAD_REQUEST, "bad arguments"))
}

/// The change an `/events?after=<n>` request names; 0 without one.
fn after(url: &str) -> Option<u64> {
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let query = query.split('#').next().unwrap_or_default();
    match query
        .split('&')
        .find_map(|part| part.strip_prefix("after="))
    {
        Some(number) => number.parse().ok(),
        None => Some(0),
    }
}

/// Whether the view may go to `url`: its own page, and nowhere else.
pub fn may_navigate(url: &str) -> bool {
    parse(url).is_some_and(|address| {
        address.scheme.eq_ignore_ascii_case("https")
            && address.host.eq_ignore_ascii_case(HOST)
            && address.port.is_none_or(|port| port == HTTPS_PORT)
            && address.path == "/"
    })
}

/// The answer to a file of the page: its bytes as the launcher gave them, with the page's limits
/// on every one (a worker's limits are its own script's).
pub fn file(path: &str, bytes: Option<Vec<u8>>) -> Answer {
    let mut answer = match bytes {
        None => Answer::text(NOT_FOUND, "not a file of this page"),
        Some(bytes) => match nui::mime(path) {
            "text/html" => Answer::new(OK, "text/html; charset=utf-8", bytes),
            mime => Answer::new(OK, mime, bytes),
        },
    };
    answer
        .headers
        .push(("content-security-policy", POLICY.to_owned()));
    answer
}

/// The answer to a call: what it gave, or the error it ended with.
pub fn reply(ok: bool, body: &Value) -> Answer {
    Answer::json(if ok { OK } else { CALL_FAILED }, body)
}

/// The answer to what the page told the host itself.
pub fn done() -> Answer {
    reply(true, &Value::Null)
}

/// The answer to an `/events` request: the changes told so far.
pub fn changes(count: u64) -> Answer {
    Answer::json(OK, &serde_json::json!({ "n": count }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PART: (bool, bool) = (false, false);
    const TOP: (bool, bool) = (true, false);

    fn none(_: &str) -> Option<String> {
        None
    }

    fn get(url: &str) -> Route {
        route("GET", url, PART, none)
    }

    fn post(url: &str, args: &str) -> Route {
        let args = args.to_owned();
        route("POST", url, PART, move |name| {
            (name == ARGUMENTS).then(|| args.clone())
        })
    }

    #[test]
    fn the_overlay_reaches_its_files_and_the_pictures_and_no_other_address() {
        assert_eq!(
            get("https://social.romevi/assets/My%20Font.woff2?v=1#x"),
            Route::File {
                path: "assets/My Font.woff2".into()
            }
        );
        for web in [
            "https://portal.romevi.net/api/v1/public/avatars/u/t",
            "HTTPS://PORTAL.romevi.net/api/v1/public/avatars/u/t",
        ] {
            assert_eq!(get(web), Route::Web, "{web}");
        }
        for blocked in [
            // A server's page, and the holder of them all.
            "https://hud.s0123456789abcdef/index.html",
            "https://frames.romevi/",
            "https://evil.example.com/",
            "https://social.romevi.evil.example.com/",
            "https://evil.social.romevi/",
            "http://social.romevi/",
            "wss://social.romevi/",
            "https://social.romevi:8443/",
            "https://user@social.romevi/",
            // Messages come from the launcher, never from a service on the web.
            "https://chat.example.com/channels?api_key=k",
            "wss://chat.example.com/connect?json=1",
            // The portal, but not like this.
            "http://portal.romevi.net/api/v1/public/avatars/u/t",
            "https://portal.romevi.net:8443/api/v1/public/avatars/u/t",
            "wss://portal.romevi.net/api/v1/public/avatars/u/t",
            // The portal with the player's rights is the launcher's, not the page's.
            "https://portal.romevi.net/",
            "https://portal.romevi.net/api/v1/launcher/friends",
            "https://portal.romevi.net/api/v1/public/../launcher/friends",
            "https://portal.romevi.net/api/v1/public/%2e%2e/launcher/friends",
            "https://portal.romevi.net/api/v1/public/..%2flauncher",
            "https://portal.romevi.net/api/v1/public/%zz",
            // This PC.
            "https://127.0.0.1/",
            "https://localhost/",
            "file:///C:/Windows/win.ini",
            "ftp://social.romevi/",
            "nonsense",
        ] {
            assert_eq!(get(blocked), Route::Blocked, "{blocked}");
        }
        assert_eq!(
            route(
                "POST",
                "https://portal.romevi.net/api/v1/public/avatars/u/t",
                PART,
                none
            ),
            Route::Blocked
        );
        assert_eq!(get("data:text/plain,hi"), Route::Engine);
        assert_eq!(get("blob:https://social.romevi/1"), Route::Engine);
        // Sent on by the portal: where to is not known here.
        assert_eq!(
            route(
                "GET",
                "https://portal.romevi.net/api/v1/public/avatars/u/t",
                (false, true),
                none
            ),
            Route::Blocked
        );
    }

    #[test]
    fn the_view_shows_its_page_and_never_another() {
        assert_eq!(
            route("GET", URL, TOP, none),
            Route::File {
                path: "index.html".into()
            }
        );
        for elsewhere in [
            "https://social.romevi/other.html",
            "https://portal.romevi.net/api/v1/public/avatars/u/t",
            "https://frames.romevi/",
            "https://hud.s1/",
            "data:text/html,x",
            "about:blank",
        ] {
            assert_eq!(
                route("GET", elsewhere, TOP, none),
                Route::Blocked,
                "{elsewhere}"
            );
            assert!(!may_navigate(elsewhere), "{elsewhere}");
        }
        assert!(may_navigate(URL));
        assert!(!may_navigate("javascript:alert(1)"));
        assert!(!may_navigate("https://social.romevi:8443/"));
    }

    #[test]
    fn a_call_is_its_name_and_its_arguments() {
        assert_eq!(
            post(
                "https://social.romevi/api/openServer",
                "%7B%22id%22%3A%22s%C3%A9%22%7D"
            ),
            Route::Call {
                name: "openServer".into(),
                args: json!({"id": "s\u{e9}"})
            }
        );
        assert_eq!(
            route("POST", "https://social.romevi/api/friends", PART, none),
            Route::Call {
                name: "friends".into(),
                args: Value::Null
            }
        );
        let status = |route: Route| match route {
            Route::Refused { status, .. } => status,
            other => panic!("{other:?}"),
        };
        for bad in [
            "https://social.romevi/api/",
            "https://social.romevi/api/a/b",
            "https://social.romevi/api/a%2fb",
            "https://social.romevi/api/a.b",
            "https://social.romevi/host/other",
        ] {
            assert_eq!(status(post(bad, "null")), 404, "{bad}");
        }
        let long = format!("https://social.romevi/api/{}", "a".repeat(MAX_NAME + 1));
        assert_eq!(status(post(&long, "null")), 404);
        assert_eq!(status(post("https://social.romevi/api/a", "%zz")), 400);
        assert_eq!(status(post("https://social.romevi/api/a", "%7B")), 400);
        let huge = "1".repeat(MAX_ARGUMENTS + 1);
        assert_eq!(status(post("https://social.romevi/api/a", &huge)), 413);
        // A call is never made by loading an address (an image, a link).
        assert_eq!(status(get("https://social.romevi/api/quit")), 404);
        assert_eq!(status(get("https://social.romevi/host/close")), 404);
        assert_eq!(
            status(post("https://social.romevi/index.html", "null")),
            405
        );
    }

    #[test]
    fn the_page_tells_the_host_what_it_draws_and_waits_for_changes() {
        let shown = "https://social.romevi/host/shown";
        assert_eq!(post(shown, "true"), Route::Shown { open: true });
        assert_eq!(post(shown, "false"), Route::Shown { open: false });
        let compact = "https://social.romevi/host/compact";
        assert_eq!(post(compact, "true"), Route::Compact { compact: true });
        assert!(matches!(
            post(compact, "null"),
            Route::Refused { status: 400, .. }
        ));
        assert!(matches!(
            post(shown, "1"),
            Route::Refused { status: 400, .. }
        ));
        assert_eq!(
            post("https://social.romevi/host/close", "null"),
            Route::Close
        );
        assert_eq!(
            get("https://social.romevi/events?after=12"),
            Route::Events { after: 12 }
        );
        assert_eq!(
            get("https://social.romevi/events"),
            Route::Events { after: 0 }
        );
        assert!(matches!(
            get("https://social.romevi/events?after=-1"),
            Route::Refused { status: 400, .. }
        ));
    }

    #[test]
    fn every_file_carries_the_page_s_limits_and_none_a_server_s_bridge() {
        let html = file("index.html", Some(b"<html></html>".to_vec()));
        assert_eq!(html.body, b"<html></html>", "given as it is");
        let script = file("assets/app.js", Some(b"1".to_vec()));
        let missing = file("nothing.js", None);
        assert_eq!((html.status, missing.status), (200, 404));
        for answer in [html, script, missing] {
            let policy = answer
                .headers
                .iter()
                .find(|(name, _)| *name == "content-security-policy")
                .map(|(_, policy)| policy.clone())
                .unwrap();
            assert!(policy.starts_with("default-src 'none'; script-src 'self';"));
            assert!(!policy.contains("unsafe-eval"));
            assert!(policy.contains("connect-src 'self';"));
        }
        let error = reply(false, &json!("no friends"));
        assert_eq!(
            (error.status, error.body.as_slice()),
            (422, &b"\"no friends\""[..])
        );
        assert_eq!(reply(true, &Value::Null).body, b"null");
        assert_eq!(changes(3).body, br#"{"n":3}"#);
    }
}
