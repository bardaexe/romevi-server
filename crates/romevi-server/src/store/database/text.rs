// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server reads of a statement's SQL before a database does: its first word (what acts
//! on a connection and not on data is refused, since the connections are shared), and its `?`s,
//! which PostgreSQL writes `$1`.

/// The words that begin a statement no script runs: each would change the connection for whoever
/// uses it next, or reach files and settings of the database's server.
const REFUSED: &[&str] = &[
    "ABORT",
    "ATTACH",
    "BEGIN",
    "CHECKPOINT",
    "COMMIT",
    "COPY",
    "DEALLOCATE",
    "DETACH",
    "DISCARD",
    "DO",
    "END",
    "EXECUTE",
    "HANDLER",
    "INSTALL",
    "KILL",
    "LISTEN",
    "LOAD",
    "LOCK",
    "NOTIFY",
    "PRAGMA",
    "PREPARE",
    "RELEASE",
    "RESET",
    "ROLLBACK",
    "SAVEPOINT",
    "SET",
    "SHUTDOWN",
    "START",
    "UNINSTALL",
    "UNLISTEN",
    "UNLOCK",
    "USE",
    "VACUUM",
];

/// The words that begin a statement which only reads.
const READS: &[&str] = &["SELECT", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "TABLE"];

/// Why `sql` is not run, if it is not.
pub(super) fn refused(sql: &str) -> Option<String> {
    let word = first_word(sql);
    if !REFUSED.contains(&word.as_str()) {
        return None;
    }
    let instead = match word.as_str() {
        "ABORT" | "BEGIN" | "COMMIT" | "END" | "RELEASE" | "ROLLBACK" | "SAVEPOINT" | "START" => {
            ": Database.Transaction runs statements together"
        }
        "PRAGMA" => ": Database.HasTable and Database.Columns read the schema",
        _ => "",
    };
    Some(format!("{word} is not for scripts{instead}"))
}

/// Whether `sql` begins with a word that only reads: it changed no row, whatever its result.
pub(super) fn reads(sql: &str) -> bool {
    READS.contains(&first_word(sql).as_str())
}

/// The first word of `sql`, in capitals, past white space, comments and brackets.
fn first_word(sql: &str) -> String {
    let mut code = String::new();
    for piece in Pieces::of(sql) {
        let Piece::Code(text) = piece else { continue };
        code.push_str(text);
        code.push(' ');
        let word = code.trim_start_matches(|c: char| c.is_whitespace() || c == '(' || c == ';');
        if !word.is_empty() {
            let end = word
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(word.len());
            return word[..end].to_ascii_uppercase();
        }
    }
    String::new()
}

/// Whether `word` (in capitals) stands in `sql` outside quotes and comments.
pub(super) fn has_word(sql: &str, word: &str) -> bool {
    Pieces::of(sql).any(|piece| match piece {
        Piece::Code(text) => text
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|part| part.eq_ignore_ascii_case(word)),
        Piece::Other(_) => false,
    })
}

/// `sql` with its `?`s written `$1`, `$2` and so on, and how many there are. A `?` in quotes or
/// a comment is none.
pub(super) fn numbered(sql: &str) -> (String, usize) {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut count = 0;
    for piece in Pieces::of(sql) {
        let text = match piece {
            Piece::Code(text) => text,
            Piece::Other(text) => {
                out.push_str(text);
                continue;
            }
        };
        for (index, part) in text.split('?').enumerate() {
            if index > 0 {
                count += 1;
                out.push_str(&format!("${count}"));
            }
            out.push_str(part);
        }
    }
    (out, count)
}

/// A name in the double quotes every database takes (MySQL as this server connects to it).
pub(crate) fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Text as a literal every database takes.
pub(crate) fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// A stretch of SQL.
#[derive(Debug, PartialEq)]
enum Piece<'a> {
    Code(&'a str),
    /// In quotes, or a comment.
    Other(&'a str),
}

/// The stretches of a statement, in order; together they are the whole of it.
struct Pieces<'a>(&'a str);

impl<'a> Pieces<'a> {
    fn of(sql: &'a str) -> Self {
        Self(sql)
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        let sql = self.0;
        if sql.is_empty() {
            return None;
        }
        let start = (0..sql.len())
            .filter(|at| sql.is_char_boundary(*at))
            .find_map(|at| other(&sql[at..]).map(|length| (at, length)));
        let (piece, rest) = match start {
            Some((0, length)) => (Piece::Other(&sql[..length]), &sql[length..]),
            Some((at, _)) => (Piece::Code(&sql[..at]), &sql[at..]),
            None => (Piece::Code(sql), ""),
        };
        self.0 = rest;
        Some(piece)
    }
}

/// How long the quoted text or the comment is that `sql` begins with, if it does; one that does
/// not end goes to the end.
fn other(sql: &str) -> Option<usize> {
    let to = |from: usize, end: &str| {
        sql[from..]
            .find(end)
            .map_or(sql.len(), |at| from + at + end.len())
    };
    match sql.as_bytes()[0] {
        // A doubled quote inside is read as two texts side by side, which comes to the same.
        quote @ (b'\'' | b'"' | b'`') => Some(to(1, char::from(quote).encode_utf8(&mut [0; 4]))),
        b'-' if sql.starts_with("--") => Some(to(2, "\n")),
        b'/' if sql.starts_with("/*") => Some(to(2, "*/")),
        b'$' => {
            let tag = sql[1..].find('$').map(|at| &sql[..at + 2])?;
            let name = &tag[1..tag.len() - 1];
            let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            (name.bytes().all(plain) && !name.starts_with(|c: char| c.is_ascii_digit()))
                .then(|| to(tag.len(), tag))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_numbered_outside_quotes_and_comments() {
        let (sql, count) = numbered(
            "INSERT INTO a (b, \"c?\") VALUES (?, 'it''s ?', ?) -- why?\n/* ? */ RETURNING $x$?$x$, ?",
        );
        assert_eq!(count, 3);
        assert_eq!(
            sql,
            "INSERT INTO a (b, \"c?\") VALUES ($1, 'it''s ?', $2) -- why?\n/* ? */ RETURNING $x$?$x$, $3"
        );
        assert_eq!(numbered("SELECT 'é?' || ?").0, "SELECT 'é?' || $1");
        assert_eq!(numbered("SELECT 'open ?"), ("SELECT 'open ?".into(), 0));
    }

    #[test]
    fn what_acts_on_the_connection_is_refused_however_it_is_written() {
        for sql in [
            "BEGIN",
            "  begin transaction",
            "/* hi */ Set x = 1",
            "-- a\nCOMMIT;",
            "; PRAGMA journal_mode = DELETE",
            "ATTACH DATABASE 'x' AS y",
        ] {
            assert!(refused(sql).is_some(), "{sql}");
        }
        for sql in [
            "SELECT 'BEGIN'",
            "INSERT INTO settings VALUES (1)",
            "WITH a AS (SELECT 1) SELECT * FROM a",
            "UPDATE a SET b = 1",
            "",
        ] {
            assert_eq!(refused(sql), None, "{sql}");
        }
        assert!(refused("BEGIN").unwrap().contains("Database.Transaction"));
    }

    #[test]
    fn a_reading_statement_is_known_by_its_first_word() {
        assert!(reads("(SELECT 1)") && reads("explain select 1"));
        assert!(has_word(
            "INSERT INTO a VALUES (1) returning id",
            "RETURNING"
        ));
        assert!(!has_word(
            "INSERT INTO a VALUES ('returning') -- returning",
            "RETURNING"
        ));
        assert!(!reads("INSERT INTO a SELECT 1") && !reads("DELETE FROM a"));
    }
}
