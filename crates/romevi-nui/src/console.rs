// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What pages write to their console, and their scripts' errors, as the log says them: with the
//! resource, the file and the line.
//!
//! The engine hands over a line's text alone, and one view holds every resource's page. So the
//! bridge in each page (`assets/bridge.js`) puts a mark before what the page writes: the resource
//! and where the call was made, each closed by [`MARK`]. An error nobody caught has no mark; the
//! engine's text begins with its file's address, which names the resource.

/// `1` puts everything pages write to their console in the log, not only warnings and errors: a
/// developer's own switch on their own PC.
pub const EVERYTHING: &str = "ROMEVI_NUI_CONSOLE";

/// Closes each part of the bridge's mark, and begins it (a control character no text has).
const MARK: char = '\u{1}';
/// Stands for `%` in the mark: the engine reads `%` as the start of a format.
const PERCENT: char = '\u{2}';
/// How the engine's text of an error nobody caught begins.
const UNCAUGHT: &str = "Error at ";
/// The most characters of a page's line in the log.
const LONGEST: usize = 4000;

/// Whether everything pages write is asked for.
pub fn everything() -> bool {
    std::env::var(EVERYTHING).as_deref() == Ok("1")
}

/// What the log says of a page's console line `message` of `level` (`warning`, `error`).
pub fn line(level: &str, message: &str) -> String {
    let (from, text) = match marked(message).or_else(|| uncaught(message)) {
        Some((resource, place, text)) if place.is_empty() => (format!("{resource} "), text),
        Some((resource, place, text)) => (format!("{resource}/{place} "), text),
        None => (String::new(), message.to_owned()),
    };
    // No control character: a page writes one line, and none that looks like another's.
    let mut said = format!("{from}{level}: {text}").replace(char::is_control, " ");
    if let Some((end, _)) = said.char_indices().nth(LONGEST) {
        said.truncate(end);
        said.push('…');
    }
    said
}

/// A line the bridge marked: the resource, the place (`ui/app.js:12`), the text.
fn marked(message: &str) -> Option<(String, String, String)> {
    // What a group of the console is called stands before the mark.
    let (group, rest) = message.split_once(MARK)?;
    let (resource, rest) = rest.split_once(MARK)?;
    let (call, text) = rest.split_once(MARK)?;
    let place = call
        .rsplit_once('@')
        .map_or(call, |(_, address)| address)
        .replace(PERCENT, "%");
    let place = address(&place).map(|(_, place)| place).unwrap_or_default();
    let text = format!("{group}{}", text.trim_start());
    Some((resource.to_owned(), place, text))
}

/// An error nobody caught: `Error at <address>:<line>:<column> <message>`.
fn uncaught(message: &str) -> Option<(String, String, String)> {
    let (at, text) = message.strip_prefix(UNCAUGHT)?.split_once(' ')?;
    let (resource, place) = address(at)?;
    Some((resource, place, text.to_owned()))
}

/// The resource and the place of `https://<resource>.<server>/<file>:<line>:<column>`.
fn address(at: &str) -> Option<(String, String)> {
    let (file, line) = at.rsplit_once(':')?.0.rsplit_once(':')?;
    line.parse::<u32>().ok()?;
    let parsed = crate::web::parse(file)?;
    let (resource, _) = parsed.host.split_once('.')?;
    let path = parsed.path.trim_start_matches('/');
    Some((resource.to_owned(), format!("{path}:{line}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_line_names_its_resource_file_and_line() {
        let said = "\u{1}shop\u{1}open@https://shop.sabc/ui/my\u{2}20app.js:12:5\u{1}no items";
        assert_eq!(
            line("warning", said),
            "shop/ui/my%20app.js:12 warning: no items"
        );
        // Objects follow the mark after a space; a group's name stands before it.
        let said = "cart \u{1}shop\u{1}\u{1} {a: 1}";
        assert_eq!(line("error", said), "shop error: cart {a: 1}");
    }

    #[test]
    fn an_error_nobody_caught_names_them_too() {
        let said = "Error at https://hud.sabc/ui/app.js:7:3 ReferenceError: x is not defined";
        assert_eq!(
            line("error", said),
            "hud/ui/app.js:7 error: ReferenceError: x is not defined"
        );
        for other in [
            "Error at nowhere",
            "Error at :0:0 Script error.",
            "Blocked by the policy",
        ] {
            assert_eq!(line("error", other), format!("error: {other}"));
        }
    }

    #[test]
    fn a_page_cannot_begin_a_line_of_its_own() {
        let said = line("error", "one\r\nINFO the server\u{1b}[2J");
        assert_eq!(said, "error: one  INFO the server [2J");
    }

    #[test]
    fn a_long_line_is_cut() {
        let said = line("error", &"é".repeat(LONGEST * 2));
        assert_eq!(said.chars().count(), LONGEST + 1);
    }
}
