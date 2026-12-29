// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The files of a configuration: the one the server is started with, those it includes, and
//! secrets.toml beside it. A file's includes count before its own keys, so the file that
//! includes has the last word; secrets.toml counts last.
use super::{
    document::Document,
    problems::{Problems, Spot},
    registry::Registry,
    statement::Statement,
    typed,
    walk::{INCLUDE, Walk},
};
use std::path::{Path, PathBuf};
use toml::{
    Spanned,
    de::{DeTable, DeValue},
};

/// The file of the secrets, read by itself when it is beside the first file.
pub const SECRETS_FILE: &str = "secrets.toml";
/// Files open at once: the first one and seven that include one another.
pub(crate) const MAX_DEPTH: usize = 8;
/// What a configuration file's name ends with.
const EXTENSION: &str = "toml";

/// What a configuration says, and the files that say it.
#[derive(Debug, Default)]
pub(crate) struct Reading {
    pub(crate) statements: Vec<Statement>,
    /// Each file read, as the owner knows it, in the order it was opened.
    pub(crate) files: Vec<String>,
    /// Everything wrong in any of them; nothing counts when there is something.
    pub(crate) problems: Problems,
    /// What the log says of keys this server no longer has.
    pub(crate) notes: Vec<String>,
}

/// Reads `file` and all it includes, files of the folder `root` (both canonical), and with
/// `secrets` also secrets.toml of that folder when it is there. A problem
/// stops nothing: those of every file are found.
pub(crate) fn read(registry: &Registry, root: &Path, file: &Path, secrets: bool) -> Reading {
    let mut reader = Reader::new(registry, root);
    reader.file(file);
    let beside = root.join(SECRETS_FILE);
    if secrets && beside.is_file() {
        reader.file(&beside);
    }
    reader.reading
}

/// Reads `file` and all it includes with the secrets, as if the files of `root` named in `instead`
/// had those texts.
pub(super) fn read_with(
    registry: &Registry,
    root: &Path,
    file: &Path,
    instead: &[(String, String)],
) -> Reading {
    let mut reader = Reader::new(registry, root);
    reader.instead = instead;
    reader.file(file);
    let beside = root.join(SECRETS_FILE);
    if beside.is_file() || reader.text_instead(&beside).is_some() {
        reader.file(&beside);
    }
    reader.reading
}

/// Reads `text` as a file called `name`, without the files it includes.
pub(super) fn read_text(registry: &Registry, name: &str, text: &str) -> Reading {
    let mut reader = Reader::new(registry, Path::new(""));
    let document = Document::of(name, text);
    reader.document(&document, name == SECRETS_FILE, |_, _, _| {});
    reader.reading
}

struct Reader<'a> {
    registry: &'a Registry,
    root: &'a Path,
    reading: Reading,
    /// The files being read, the first one first: each includes the next.
    open: Vec<PathBuf>,
    /// Every file read or being read: a file counts once, where it is first included.
    read: Vec<PathBuf>,
    /// Texts that count in place of what files of the folder hold, by name.
    instead: &'a [(String, String)],
}

impl<'a> Reader<'a> {
    fn new(registry: &'a Registry, root: &'a Path) -> Self {
        Self {
            registry,
            root,
            reading: Reading::default(),
            open: Vec::new(),
            read: Vec::new(),
            instead: &[],
        }
    }

    /// The text that counts in place of the file at `path`, if there is one.
    fn text_instead(&self, path: &Path) -> Option<&'a str> {
        let name = place_in(self.root, path);
        let found = self.instead.iter().find(|(file, _)| *file == name);
        found.map(|(_, text)| text.as_str())
    }

    /// One file, already known to be in the server's folder.
    fn file(&mut self, path: &Path) {
        let shown = place_in(self.root, path);
        self.read.push(path.to_path_buf());
        self.reading.files.push(shown.clone());
        let read = match self.text_instead(path) {
            Some(text) => Ok(Document::of(&shown, text)),
            None => Document::read(path, &shown),
        };
        let document = match read {
            Ok(document) => document,
            Err(why) => return self.reading.problems.add(&Spot::whole(&shown), why),
        };
        let secrets = path == self.root.join(SECRETS_FILE);
        self.document(&document, secrets, |reader, document, table| {
            reader.open.push(path.to_path_buf());
            reader.includes(document, table);
            reader.open.pop();
        });
    }

    /// What `document` says: what `includes` reads first, then its own keys. secrets.toml
    /// includes nothing.
    fn document(
        &mut self,
        document: &Document,
        secrets: bool,
        includes: impl FnOnce(&mut Self, &Document, &DeTable<'_>),
    ) {
        let table = match document.parse() {
            Ok(table) => table,
            Err(errors) => {
                for (spot, message) in errors {
                    self.reading.problems.add(&spot, message);
                }
                return;
            }
        };
        if !secrets {
            includes(self, document, table.get_ref());
        }
        Walk {
            registry: self.registry,
            document,
            secrets,
            statements: &mut self.reading.statements,
            problems: &mut self.reading.problems,
            notes: &mut self.reading.notes,
        }
        .table("", table.get_ref());
    }

    /// Reads the files of the root key `include`, in the list's order.
    fn includes(&mut self, document: &Document, table: &DeTable<'_>) {
        let Some(value) = table.get(INCLUDE) else {
            return;
        };
        let Some(files) = value.get_ref().as_array() else {
            let found = typed::kind(value.get_ref());
            let message = format!("include takes a list ([\"permissions.toml\"]), not {found}");
            let spot = document.spot(value.span().start);
            return self.reading.problems.add(&spot, message);
        };
        for file in files.iter() {
            match self.included(file) {
                Ok(path) if self.read.contains(&path) => {}
                Ok(path) => self.file(&path),
                Err(why) => self
                    .reading
                    .problems
                    .add(&document.spot(file.span().start), why),
            }
        }
    }

    /// The path of an included file, or why it cannot be included here.
    fn included(&self, file: &Spanned<DeValue<'_>>) -> Result<PathBuf, String> {
        let Some(name) = file.get_ref().as_str() else {
            return Err("include lists file names in quotes".to_owned());
        };
        let path = match self.text_instead(&self.root.join(name)) {
            Some(_) => self.root.join(name),
            None => find(self.root, name)?,
        };
        if path == self.root.join(SECRETS_FILE) {
            return Err(format!(
                "{SECRETS_FILE} is read by itself when it is there; take it out of include"
            ));
        }
        if self.open.contains(&path) {
            return Err(format!(
                "{name} would include itself, directly or through another file"
            ));
        }
        if self.open.len() >= MAX_DEPTH {
            return Err(format!(
                "files include one another at most {MAX_DEPTH} deep"
            ));
        }
        Ok(path)
    }
}

/// The file `name` of the folder `root` (canonical), or why it is not one a configuration may
/// name.
pub(crate) fn find(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join(name);
    if path
        .extension()
        .is_none_or(|extension| extension != EXTENSION)
    {
        return Err(format!("{name} is not a .{EXTENSION} file"));
    }
    let Ok(path) = path.canonicalize() else {
        return Err(format!("there is no file {name} in the server's folder"));
    };
    if !path.starts_with(root) {
        return Err(format!("{name} is outside the server's folder"));
    }
    if !path.is_file() {
        return Err(format!("{name} is not a file"));
    }
    Ok(path)
}

/// `path` as the owner knows it: its place in the folder `root`, with `/`.
fn place_in(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let parts = relative
        .components()
        .map(|part| part.as_os_str().to_string_lossy());
    parts.collect::<Vec<_>>().join("/")
}

/// `path` for a message: without the `\\?\` Windows puts before a drive's letter in a path it
/// looked up.
pub fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(plain) if plain.as_bytes().get(1) == Some(&b':') => plain.to_owned(),
        _ => text,
    }
}

#[cfg(test)]
mod shown_tests {
    use super::*;

    #[test]
    fn a_path_is_shown_as_it_is_written() {
        for (path, said) in [
            (r"\\?\C:\server\db", r"C:\server\db"),
            (r"\\?\UNC\nas\server", r"\\?\UNC\nas\server"),
            ("/srv/db", "/srv/db"),
            ("db", "db"),
        ] {
            assert_eq!(shown(Path::new(path)), said);
        }
    }
}
