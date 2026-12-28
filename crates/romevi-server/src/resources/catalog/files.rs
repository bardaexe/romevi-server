// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Where a resource's files come from (its folder or the portal's assets), read within the
//! loader's limits, and its page's files.
use super::{Index, LoadError, Ui};
use romevi_script::manifest::{self, Manifest};
use romevi_session::nui;
use romevi_session::resource::{self, NOT_READ};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// The resources folder: as configured (for messages), as found on disk, and what is in it.
pub(super) struct Folders {
    pub(super) root: PathBuf,
    pub(super) canonical: Option<PathBuf>,
    pub(super) index: Index,
}

impl Folders {
    /// The folder of the resource called `name`: on disk, and as the owner knows it.
    pub(super) fn locate(&self, name: &str) -> Result<(PathBuf, PathBuf), LoadError> {
        let root = self
            .canonical
            .as_deref()
            .ok_or_else(|| LoadError::NoResources(self.root.clone()))?;
        let relative = match self.index.resources.get(name).map(Vec::as_slice) {
            Some([one]) => one,
            Some(many) if !many.is_empty() => {
                return Err(LoadError::Duplicate {
                    name: name.into(),
                    folders: many.iter().map(|f| self.root.join(f)).collect(),
                });
            }
            _ => {
                return Err(LoadError::NotFound {
                    name: name.into(),
                    root: self.root.clone(),
                });
            }
        };
        let shown = self.root.join(relative);
        let folder = root
            .join(relative)
            .canonicalize()
            .map_err(|_| LoadError::Escapes(shown.clone()))?;
        if !folder.starts_with(root) {
            return Err(LoadError::Escapes(shown));
        }
        Ok((folder, shown))
    }
}

pub(super) enum Source<'a> {
    /// On disk, and as the owner knows it (for messages).
    Folder(PathBuf, PathBuf),
    Memory(&'a BTreeMap<String, Vec<u8>>),
}

impl Source<'_> {
    /// A file of the resource, named by the manifest's `list`.
    pub(super) fn read(&self, list: &'static str, path: &str) -> Result<Vec<u8>, LoadError> {
        match self {
            Source::Folder(folder, shown) => read((folder, shown), list, path),
            Source::Memory(files) => {
                let bytes = files.get(path).ok_or_else(|| LoadError::Missing {
                    list,
                    path: path.into(),
                    folder: "the portal's copy of this asset".into(),
                })?;
                if bytes.len() > resource::MAX_FILE {
                    return Err(LoadError::TooBig {
                        path: path.into(),
                        size: bytes.len(),
                    });
                }
                Ok(bytes.clone())
            }
        }
    }

    /// A page's file: of any kind, and larger than a script may be.
    pub(super) fn read_limited(
        &self,
        list: &'static str,
        path: &str,
        limit: usize,
    ) -> Result<Vec<u8>, LoadError> {
        match self {
            Source::Folder(folder, shown) => read_limited((folder, shown), list, path, limit),
            Source::Memory(files) => {
                let bytes = files.get(path).ok_or_else(|| LoadError::Missing {
                    list,
                    path: path.into(),
                    folder: self.shown(),
                })?;
                if bytes.len() > limit {
                    return Err(LoadError::PageFileTooBig {
                        path: path.into(),
                        size: bytes.len(),
                    });
                }
                Ok(bytes.clone())
            }
        }
    }

    /// Every file of the resource, for the patterns of a page's `files`.
    pub(super) fn list(&self) -> Result<Vec<String>, LoadError> {
        Ok(match self {
            Source::Folder(folder, _) => {
                let mut paths = Vec::new();
                walk(folder, "", 0, &mut paths);
                paths.sort();
                paths
            }
            Source::Memory(files) => files.keys().cloned().collect(),
        })
    }

    /// Where the resource is, for messages.
    pub(super) fn shown(&self) -> String {
        match self {
            Source::Folder(_, shown) => shown.display().to_string(),
            Source::Memory(_) => "the portal's copy of this asset".into(),
        }
    }

    /// Whether the resource has a file at `path`.
    fn has(&self, path: &str) -> bool {
        match self {
            Source::Folder(folder, _) => folder.join(path).is_file(),
            Source::Memory(files) => files.contains_key(path),
        }
    }

    /// The resource's manifest: its file's name, and its text.
    pub(super) fn manifest(&self) -> Result<(&'static str, Vec<u8>), LoadError> {
        let found = manifest::find(|name| self.has(name));
        let file = match found {
            Ok(Some(file)) => file,
            Ok(None) => return Err(LoadError::NoManifest(self.shown().into())),
            Err(wrong) => {
                return Err(LoadError::WrongName {
                    folder: self.shown().into(),
                    wrong,
                });
            }
        };
        Ok((file, self.read("manifest", file)?))
    }
}

/// What the console says of the files that are not read because another is: a manifest beside
/// `file`, the one that is used, and a file beside a `.lua` one of the same name.
pub(super) fn left_beside(source: &Source, file: &str, manifest: &Manifest) -> Vec<String> {
    let mut said = manifest::left_beside(file, |name| source.has(name));
    let lists = [&manifest.scripts, &manifest.maps, &manifest.files];
    said.extend(lists.into_iter().flatten().filter_map(|path| {
        let stem = path.strip_suffix(manifest::SCRIPT_EXTENSION)?;
        let other = format!("{stem}{NOT_READ}");
        source
            .has(&other)
            .then(|| format!("{other} is not read: {path} is used; delete {other}"))
    }));
    said
}

/// The page of a resource: `page` and everything `patterns` (its `files`) name.
/// The pages a resource shows: over the screen (`ui_page`) and in the world (`dui_pages`), and
/// its game movies (`gfx_movies`), which come with the page's files.
#[derive(Clone, Copy)]
pub(super) struct Pages<'a> {
    pub page: Option<&'a str>,
    pub dui_pages: &'a [String],
    pub gfx_movies: &'a [String],
}

impl Pages<'_> {
    /// Add the pages to `paths`, each one of the resource's files (`listed`): a page need not
    /// be in `files` too, naming it once is enough.
    fn add_to(
        &self,
        source: &Source,
        listed: &[String],
        paths: &mut BTreeSet<String>,
    ) -> Result<(), LoadError> {
        let named = self
            .page
            .map(|page| ("ui_page", page))
            .into_iter()
            .chain(
                self.dui_pages
                    .iter()
                    .map(|page| ("dui_pages", page.as_str())),
            )
            .chain(
                self.gfx_movies
                    .iter()
                    .map(|movie| ("gfx_movies", movie.as_str())),
            );
        for (key, page) in named {
            if !listed.iter().any(|path| path == page) {
                return Err(LoadError::NoPage {
                    key,
                    page: page.into(),
                    folder: source.shown(),
                });
            }
            paths.insert(page.to_owned());
        }
        Ok(())
    }
}

pub(super) fn load_page(
    source: &Source,
    pages: Pages<'_>,
    patterns: &[String],
    sites: &[String],
    server_files: &BTreeSet<&String>,
) -> Result<Ui, LoadError> {
    let listed = source.list()?;
    let mut paths = BTreeSet::new();
    for pattern in patterns {
        if nui::is_glob(pattern) {
            let before = paths.len();
            paths.extend(
                listed
                    .iter()
                    .filter(|path| nui::glob(pattern, path) && nui::check_path(path).is_ok())
                    .cloned(),
            );
            if paths.len() == before && !listed.iter().any(|path| nui::glob(pattern, path)) {
                return Err(LoadError::NoMatch(pattern.clone()));
            }
        } else {
            paths.insert(pattern.clone());
        }
    }
    pages.add_to(source, &listed, &mut paths)?;
    // A pattern never hands players the server's scripts or the manifest.
    paths.retain(|path| !server_files.contains(path) && !manifest::is_manifest(path));
    if paths.len() > nui::MAX_FILES {
        return Err(LoadError::PageFiles(paths.len()));
    }
    let mut files = BTreeMap::new();
    let mut total = 0usize;
    for path in paths {
        let bytes = source.read_limited("files", &path, nui::MAX_FILE)?;
        total += bytes.len();
        if total > nui::MAX_BUNDLE {
            return Err(LoadError::PageSize(total));
        }
        files.insert(path, bytes);
    }
    let mut index =
        nui::UiIndex::build_with_movies(pages.page, pages.dui_pages, pages.gfx_movies, &files)
            .map_err(|_| LoadError::PageList("two of its files differ only in case".into()))?;
    index.sites = sites.to_vec();
    let encoded = index
        .encode()
        .map_err(|_| LoadError::PageList("the list of its files is too long".into()))?;
    let hash = resource::hash(&encoded);
    let mut blobs = BTreeMap::new();
    for (file, bytes) in index.files.iter().zip(files.into_values()) {
        blobs.insert(file.hash.clone(), std::sync::Arc::new(bytes));
    }
    Ok(Ui {
        index,
        encoded: std::sync::Arc::new(encoded),
        hash,
        blobs,
    })
}

/// How deep `walk` goes into folders.
const MAX_DEPTH: usize = 16;
/// The most paths `walk` lists.
const MAX_PATHS: usize = 65_536;

/// Every file under `folder`, as paths with `/`, links and dot-folders left out.
pub(super) fn walk(folder: &Path, relative: &str, depth: usize, output: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if name.starts_with('.') || name == "node_modules" || kind.is_symlink() {
            continue;
        }
        let path = if relative.is_empty() {
            name
        } else {
            format!("{relative}/{name}")
        };
        if kind.is_dir() {
            if depth < MAX_DEPTH {
                walk(&entry.path(), &path, depth + 1, output);
            }
        } else if output.len() < MAX_PATHS {
            output.push(path);
        }
    }
}

/// A file of the resource named by the manifest's `list`: at most [`resource::MAX_FILE`].
pub(super) fn read(
    location: (&Path, &Path),
    list: &'static str,
    path: &str,
) -> Result<Vec<u8>, LoadError> {
    read_limited(location, list, path, resource::MAX_FILE).map_err(|error| match error {
        LoadError::PageFileTooBig { path, size } => LoadError::TooBig { path, size },
        other => other,
    })
}

/// `path` inside the resource's `folder` (on disk, canonical; `shown` as the owner knows it),
/// at most `limit` bytes: never more than one byte past it is read.
pub(super) fn read_limited(
    (folder, shown): (&Path, &Path),
    list: &'static str,
    path: &str,
    limit: usize,
) -> Result<Vec<u8>, LoadError> {
    let missing = || LoadError::Missing {
        list,
        path: path.to_owned(),
        folder: shown.display().to_string(),
    };
    let joined = folder.join(path);
    if !joined.is_file() {
        return Err(missing());
    }
    let real = joined.canonicalize().map_err(|_| missing())?;
    if !real.starts_with(folder) {
        return Err(LoadError::Escapes(shown.join(path)));
    }
    let unreadable = |error| LoadError::Unreadable {
        path: path.to_owned(),
        error,
    };
    let file = fs::File::open(&real).map_err(unreadable)?;
    let mut bytes = Vec::new();
    (&file)
        .take(u64::try_from(limit).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() > limit {
        let size = file
            .metadata()
            .ok()
            .and_then(|meta| usize::try_from(meta.len()).ok())
            .unwrap_or(bytes.len());
        return Err(LoadError::PageFileTooBig {
            path: path.to_owned(),
            size,
        });
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    pub(super) fn a_file_too_large_is_refused_without_reading_it_all() {
        let folder = std::env::temp_dir().join(format!(
            "romevi-catalog-test-{}-{}",
            std::process::id(),
            crate::app::hub::wall_clock()
        ));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let script = fs::File::create(folder.join("big.lua")).unwrap();
        script
            .set_len(u64::try_from(resource::MAX_FILE).unwrap() + 1)
            .unwrap();
        let page = fs::File::create(folder.join("big.png")).unwrap();
        // Far past a page's file: only one byte past the limit is ever read.
        page.set_len(u64::try_from(nui::MAX_FILE).unwrap() * 4)
            .unwrap();
        let canonical = folder.canonicalize().unwrap();
        let location = (canonical.as_path(), folder.as_path());
        let script = read(location, "scripts", "big.lua")
            .unwrap_err()
            .to_string();
        let page = read_limited(location, "files", "big.png", nui::MAX_FILE)
            .unwrap_err()
            .to_string();
        let missing = read(location, "scripts", "nope.lua")
            .unwrap_err()
            .to_string();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(
            script,
            "big.lua is 1024 KiB; a resource file can be at most 1024 KiB"
        );
        assert_eq!(
            page,
            "big.png is 64.0 MiB; a page's file can be at most 16.0 MiB"
        );
        assert_eq!(
            missing,
            format!(
                "`scripts` names nope.lua, which does not exist in {}",
                folder.display()
            )
        );
    }

    /// One of the wrong extension beside the file that is used is named, and nothing else is.
    #[test]
    fn a_file_left_beside_the_one_that_is_used_is_named() {
        let files = ["manifest", "server", "alone"]
            .into_iter()
            .map(|stem| (format!("{stem}{NOT_READ}"), Vec::new()))
            .collect();
        let manifest = Manifest::parse(b"scripts = ['server.lua', 'other.lua']").unwrap();
        let said = left_beside(&Source::Memory(&files), manifest::FILE, &manifest);
        let pairs = [("manifest", manifest::FILE), ("server", "server.lua")];
        let expected = pairs.map(|(stem, used)| {
            format!("{stem}{NOT_READ} is not read: {used} is used; delete {stem}{NOT_READ}")
        });
        assert_eq!(said, expected);
    }
}
