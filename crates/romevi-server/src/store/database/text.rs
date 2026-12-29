// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the server reads of a statement's SQL before a database does: its first word (what acts
//! on a connection and not on data is refused, since the connections are shared), and its `?`s,
//! which PostgreSQL writes `$1`.

use super::Kind;

/// The words that begin a statement no script runs: each would change the connection for whoever
/// uses it next, or reach files and settings of the database's server. (MariaDB runs `IF`, `LOOP`
/// and the like as statements, with any of the others inside.)
const REFUSED: &[&str] = &[
    "ABORT",
    "ATTACH",
    "BEGIN",
    "CASE",
    "CHECKPOINT",
    "COMMIT",
    "COPY",
    "DEALLOCATE",
    "DETACH",
    "DISCARD",
    "DO",
    "END",
    "EXECUTE",
    "FOR",
    "HANDLER",
    "IF",
    "INSTALL",
    "KILL",
    "LISTEN",
    "LOAD",
    "LOCK",
    "LOOP",
    "NOTIFY",
    "PRAGMA",
    "PREPARE",
    "RELEASE",
    "REPEAT",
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
    "WHILE",
    "XA",
];

/// The words that begin a statement which only reads.
const READS: &[&str] = &["SELECT", "SHOW", "EXPLAIN", "DESCRIBE", "DESC", "TABLE"];

/// Why `sql` is not run, if it is not.
pub(super) fn refused(kind: Kind, sql: &str) -> Option<String> {
    let mysql = kind == Kind::Mysql;
    // MySQL and MariaDB run what is in it.
    let runs = |piece: Piece<'_>| matches!(piece, Piece::Comment(text) if text.starts_with("/*!") || text.starts_with("/*M!"));
    if mysql && Pieces::of(kind, sql).any(runs) {
        return Some("a comment that is run (/*! ... */) is not for scripts".to_owned());
    }
    let (word, labelled) = opening(kind, sql);
    if mysql && labelled {
        return Some("a block with a label is not for scripts".to_owned());
    }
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
pub(super) fn reads(kind: Kind, sql: &str) -> bool {
    READS.contains(&opening(kind, sql).0.as_str())
}

/// The first word of `sql`, in capitals, past white space, comments and brackets, and whether it
/// is a label (`name:`). A statement that begins with something else has no first word.
fn opening(kind: Kind, sql: &str) -> (String, bool) {
    // SQLite takes the mark some editors begin a file with for white space.
    const MARK: char = '\u{feff}';
    let mut word: Option<String> = None;
    for piece in Pieces::of(kind, sql) {
        let mut rest = match piece {
            Piece::Comment(_) => continue,
            Piece::Quoted(_) if word.is_none() => {
                word = Some(String::new());
                continue;
            }
            Piece::Quoted(_) => break,
            Piece::Code(text) => text,
        };
        if word.is_none() {
            let blank = |c: char| c.is_whitespace() || matches!(c, '(' | ';' | MARK);
            rest = rest.trim_start_matches(blank);
            if rest.is_empty() {
                continue;
            }
            let end = rest.find(|c: char| !c.is_ascii_alphabetic());
            let (first, more) = rest.split_at(end.unwrap_or(rest.len()));
            word = Some(first.to_ascii_uppercase());
            rest = more.trim_start_matches(|c: char| c.is_alphanumeric() || matches!(c, '_' | '$'));
        }
        rest = rest.trim_start();
        if !rest.is_empty() {
            return (word.unwrap_or_default(), rest.starts_with(':'));
        }
    }
    (word.unwrap_or_default(), false)
}

/// Whether `word` (in capitals) stands in `sql` outside quotes and comments.
pub(super) fn has_word(kind: Kind, sql: &str, word: &str) -> bool {
    Pieces::of(kind, sql).any(|piece| match piece {
        Piece::Code(text) => text
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|part| part.eq_ignore_ascii_case(word)),
        Piece::Quoted(_) | Piece::Comment(_) => false,
    })
}

/// `sql`, which is for PostgreSQL, with its `?`s written `$1`, `$2` and so on, and how many there are. A `?` in quotes or
/// a comment is none.
pub(super) fn numbered(sql: &str) -> (String, usize) {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut count = 0;
    for piece in Pieces::of(Kind::Postgres, sql) {
        let text = match piece {
            Piece::Code(text) => text,
            Piece::Quoted(text) | Piece::Comment(text) => {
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
    /// With its quotes.
    Quoted(&'a str),
    Comment(&'a str),
}

/// The stretches of a statement, in order; together they are the whole of it.
struct Pieces<'a> {
    /// What a comment and a quote is differs.
    kind: Kind,
    sql: &'a str,
}

impl<'a> Pieces<'a> {
    fn of(kind: Kind, sql: &'a str) -> Self {
        Self { kind, sql }
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        let sql = self.sql;
        if sql.is_empty() {
            return None;
        }
        let start = (0..sql.len())
            .filter(|at| sql.is_char_boundary(*at))
            .find_map(|at| Some((at, other(self.kind, &sql[at..])?)));
        let (piece, rest) = match start {
            Some((0, piece)) => {
                let (Piece::Code(text) | Piece::Quoted(text) | Piece::Comment(text)) = piece;
                (piece, &sql[text.len()..])
            }
            Some((at, _)) => (Piece::Code(&sql[..at]), &sql[at..]),
            None => (Piece::Code(sql), ""),
        };
        self.sql = rest;
        Some(piece)
    }
}

/// The quoted text or the comment that `sql` begins with, if it does; one that does not end goes
/// to the end.
fn other(kind: Kind, sql: &str) -> Option<Piece<'_>> {
    let (mysql, postgres) = (kind == Kind::Mysql, kind == Kind::Postgres);
    let to = |from: usize, end: &str| {
        let found = sql[from..].find(end);
        &sql[..found.map_or(sql.len(), |at| from + at + end.len())]
    };
    match sql.as_bytes()[0] {
        b'`' if postgres => None,
        // A doubled quote inside is read as two texts side by side, which comes to the same.
        quote @ (b'\'' | b'"' | b'`') => {
            let end = char::from(quote);
            Some(Piece::Quoted(to(1, end.encode_utf8(&mut [0; 4]))))
        }
        // `1--1` is a sum in MySQL: there white space has to follow.
        b'-' if sql.starts_with("--") => {
            let next = sql[2..].chars().next();
            let comment = !mysql || next.is_none_or(|c| c.is_whitespace() || c.is_control());
            comment.then(|| Piece::Comment(to(2, "\n")))
        }
        b'#' if mysql => Some(Piece::Comment(to(1, "\n"))),
        b'/' if sql.starts_with("/*") => Some(Piece::Comment(match postgres {
            true => nested(sql),
            false => to(2, "*/"),
        })),
        b'$' if postgres => {
            let tag = sql[1..].find('$').map(|at| &sql[..at + 2])?;
            let name = &tag[1..tag.len() - 1];
            let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
            (name.bytes().all(plain) && !name.starts_with(|c: char| c.is_ascii_digit()))
                .then(|| Piece::Quoted(to(tag.len(), tag)))
        }
        _ => None,
    }
}

/// The comment `sql` begins with, in which others may stand, as PostgreSQL reads it.
fn nested(sql: &str) -> &str {
    let (mut depth, mut at) = (0, 0);
    while let Some(pair) = sql.as_bytes().get(at..at + 2) {
        match pair {
            b"/*" => depth += 1,
            b"*/" => depth -= 1,
            _ => {
                at += 1;
                continue;
            }
        }
        at += 2;
        if depth == 0 {
            return &sql[..at];
        }
    }
    sql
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

    const KINDS: [Kind; 3] = [Kind::Sqlite, Kind::Mysql, Kind::Postgres];

    #[test]
    fn what_acts_on_the_connection_is_refused_however_it_is_written() {
        for sql in [
            "BEGIN",
            "  begin transaction",
            "/* hi */ Set x = 1",
            "-- a\nCOMMIT;",
            "; PRAGMA journal_mode = DELETE",
            "ATTACH DATABASE 'x' AS y",
            "\u{feff}BEGIN",
        ] {
            for kind in KINDS {
                assert!(refused(kind, sql).is_some(), "{sql}");
            }
        }
        for sql in [
            "SELECT 'BEGIN'",
            "INSERT INTO settings VALUES (1)",
            "WITH a AS (SELECT 1) SELECT * FROM a",
            "UPDATE a SET b = 1",
            "INSERT INTO a VALUES ('/*! no */')",
            "",
        ] {
            for kind in KINDS {
                assert_eq!(refused(kind, sql), None, "{sql}");
            }
        }
        let why = refused(Kind::Sqlite, "BEGIN").unwrap();
        assert!(why.contains("Database.Transaction"));
    }

    #[test]
    fn each_databases_own_comments_hide_nothing() {
        for sql in [
            "/*! SET @@SESSION.sql_mode = '' */",
            "/*!50000 COMMIT */",
            "/*M! ROLLBACK */",
            "/*M!100100 ROLLBACK */",
            "SELECT 1 /*! INTO OUTFILE 'x' */",
            "# SELECT\nBEGIN",
            "#\n# x\n SET a = 1",
            "IF 1 THEN SET SESSION sql_mode = ''; END IF",
            "here: BEGIN NOT ATOMIC SET @a = 1; END",
            "h1_ /* x */ : LOOP SET @a = 1; END LOOP",
            "`here`: LOOP SET @a = 1; END LOOP",
            "XA START 'x'",
        ] {
            assert!(refused(Kind::Mysql, sql).is_some(), "{sql}");
        }
        assert_eq!(refused(Kind::Mysql, "# BEGIN\nSELECT 1"), None);
        assert_eq!(refused(Kind::Mysql, "SELECT 5--/*\n1"), None);
        for sql in ["/* /* */ SELECT */ COMMIT", "/*/**/*/ SET a = 1"] {
            assert!(refused(Kind::Postgres, sql).is_some(), "{sql}");
        }
        let hidden = "/* a /* b */ COMMIT */ SELECT 1";
        assert_eq!(refused(Kind::Postgres, hidden), None);
        // The others end the comment at the first end.
        for kind in [Kind::Sqlite, Kind::Mysql] {
            assert!(refused(kind, hidden).is_some());
        }
        assert_eq!(numbered("/* /* ? */ ? */ SELECT ?").1, 1);
        assert_eq!(numbered("/* é /* ? */ ?"), ("/* é /* ? */ ?".into(), 0));
    }

    #[test]
    fn a_reading_statement_is_known_by_its_first_word() {
        let kind = Kind::Postgres;
        assert!(reads(kind, "(SELECT 1)") && reads(kind, "explain select 1"));
        let insert = "INSERT INTO a VALUES (1) returning id";
        assert!(has_word(kind, insert, "RETURNING"));
        let insert = "INSERT INTO a VALUES ('returning') -- returning";
        assert!(!has_word(kind, insert, "RETURNING"));
        assert!(!reads(kind, "INSERT INTO a SELECT 1") && !reads(kind, "DELETE FROM a"));
    }
}
