// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use romevi_script::manifest::{self, Manifest, ManifestError};
use romevi_session::resource::{self, NameProblem, ResourceInfo, cache::CachedResource};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
/// A loaded resource.
pub(super) struct Bundle {
    /// Its name and version, as players see them.
    pub info: ResourceInfo,
    /// Its scripts, data files and manifest: the server's alone.
    pub scripts: CachedResource,
    pub manifest: Manifest,
    /// Its page, when it has one.
    pub ui: Option<Ui>,
}

/// A resource's page as players download it: the index, and every file by its hash.
pub(super) struct Ui {
    pub index: resource::ui::UiIndex,
    /// The index as sent, and its hash: the name of this version of the page.
    pub encoded: std::sync::Arc<Vec<u8>>,
    pub hash: String,
    pub blobs: BTreeMap<String, std::sync::Arc<Vec<u8>>>,
}

impl Ui {
    /// What `UI <resource>` answers.
    pub fn frame(&self) -> String {
        format!("UI {} {}", self.encoded.len(), self.hash)
    }
}
/// Resources held only in memory (assets from the portal): name → path → bytes.
pub type Assets = BTreeMap<String, BTreeMap<String, Vec<u8>>>;

/// Why a resource did not load, in words for whoever wrote or hosts it: what is wrong, in which
/// file (and line, when known), and what to do about it.
#[derive(Debug, thiserror::Error)]
pub(super) enum LoadError {
    #[error("{0}")]
    Name(NameProblem),
    #[error(
        "there is no resources folder ({}); create it and put the resource's folder inside",
        .0.display()
    )]
    NoResources(PathBuf),
    #[error(
        "there is no folder called `{name}` in {} (nor in a [category] folder inside it)",
        .root.display()
    )]
    NotFound { name: String, root: PathBuf },
    #[error(
        "{} folders are called `{name}`: {}; a resource is named after its folder, so rename \
         all but one",
        .folders.len(),
        .folders.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(" and ")
    )]
    Duplicate { name: String, folders: Vec<PathBuf> },
    #[error(
        "there is no category folder called `{name}` in {} (categories are folders whose name \
         is in brackets, such as resources/[core])",
        .root.display()
    )]
    NoCategory { name: String, root: PathBuf },
    #[error(
        "{} leads outside the resources folder (a link?); resources must be inside it",
        .0.display()
    )]
    Escapes(PathBuf),
    #[error(
        "{} has no manifest.lua; every resource needs one, listing its scripts \
         (scripts {{ 'server.lua' }})",
        .0.display()
    )]
    NoManifest(PathBuf),
    #[error("{0}")]
    Manifest(ManifestError),
    #[error("`{list}` names {path}, which does not exist in {folder}")]
    Missing {
        list: &'static str,
        path: String,
        folder: String,
    },
    #[error("{path} could not be read: {error}")]
    Unreadable { path: String, error: std::io::Error },
    #[error("{path} is {} KiB; a resource file can be at most 1024 KiB", .size / 1024)]
    TooBig { path: String, size: usize },
    #[error(
        "{path} is {}; a page's file can be at most {}",
        mebibytes(*.size),
        mebibytes(resource::ui::MAX_FILE)
    )]
    PageFileTooBig { path: String, size: usize },
    #[error(
        "`ui_page` is {page}, which does not exist in {folder}; build the page first if it \
         comes from a bundler (npm run build), and name the built index.html"
    )]
    NoPage { page: String, folder: String },
    #[error("in `files`, `{0}` matches no file of the resource; the page would miss it")]
    NoMatch(String),
    #[error("its page has {0} files; a page has at most {max}", max = resource::ui::MAX_FILES)]
    PageFiles(usize),
    #[error(
        "its page weighs {}; a page can be at most {}",
        mebibytes(*.0),
        mebibytes(resource::ui::MAX_BUNDLE)
    )]
    PageSize(usize),
    #[error("its page could not be listed: {0}")]
    PageList(String),
    #[error("`{0}` lists manifest.lua; leave it out: the server makes the players' copy itself")]
    ManifestListed(&'static str),
    #[error("it depends on `{name}`, which did not load: {reason}")]
    Dependency { name: String, reason: String },
    #[error(
        "its dependencies go round in a cycle ({}); one of them must stop depending on the other",
        .0.join(" → ")
    )]
    Cycle(Vec<String>),
    #[error("{0}")]
    Again(String),
    #[error(
        "more than {} resources would run; that is the most a server runs",
        resource::MAX_RESOURCES
    )]
    Limit,
}

impl From<NameProblem> for LoadError {
    fn from(problem: NameProblem) -> Self {
        Self::Name(problem)
    }
}

impl From<ManifestError> for LoadError {
    fn from(error: ManifestError) -> Self {
        Self::Manifest(error)
    }
}

/// What loading the start list produced: the resources that loaded, in start order
/// (dependencies first), and the ones that did not, each with why.
#[derive(Default)]
pub(super) struct Loaded {
    pub bundles: Vec<Bundle>,
    pub failed: Vec<(String, String)>,
}

/// [`load_with_assets`] without portal assets.
#[cfg(test)]
pub(super) fn load_selected(root: &Path, names: &[String]) -> Loaded {
    load_with_assets(root, names, &Assets::new())
}

/// Loads the resources `names` (resource names and categories), their dependencies first, from
/// the portal's `assets` or the resources folder `root`. Never fails: what cannot load is in
/// [`Loaded::failed`], with why.
pub(super) fn load_with_assets(root: &Path, names: &[String], assets: &Assets) -> Loaded {
    let index = Index::scan(root);
    let mut loader = Loader {
        folders: Folders {
            root: root.to_path_buf(),
            canonical: root.canonicalize().ok(),
            index,
        },
        assets,
        bundles: BTreeMap::new(),
        order: Vec::new(),
        failed: BTreeMap::new(),
        chain: Vec::new(),
    };
    let mut wanted: Vec<String> = Vec::new();
    for name in names {
        if !is_category(name) {
            if !wanted.contains(name) {
                wanted.push(name.clone());
            }
            continue;
        }
        match loader.folders.index.members(name) {
            Some(members) => {
                for member in members {
                    if !wanted.contains(member) {
                        wanted.push(member.clone());
                    }
                }
            }
            None => {
                let missing = LoadError::NoCategory {
                    name: name.clone(),
                    root: root.to_path_buf(),
                };
                loader.failed.insert(name.clone(), missing.to_string());
            }
        }
    }
    for name in &wanted {
        if let Err(error) = loader.visit(name) {
            loader
                .failed
                .entry(name.clone())
                .or_insert_with(|| error.to_string());
        }
    }
    let Loader {
        mut bundles,
        order,
        mut failed,
        ..
    } = loader;
    let mut taken: Vec<Bundle> = Vec::new();
    let mut pages = 0usize;
    for name in order {
        let Some(bundle) = bundles.remove(&name) else {
            continue;
        };
        if let Some(dependency) = bundle
            .manifest
            .dependencies
            .iter()
            .find(|dependency| !taken.iter().any(|b| b.info.name == **dependency))
        {
            failed.insert(
                name,
                format!("it depends on `{dependency}`, which did not load"),
            );
            continue;
        }
        let page = bundle.ui.as_ref().map_or(0, |ui| ui.index.size());
        if pages + page > resource::ui::MAX_DOWNLOAD {
            failed.insert(
                name,
                format!(
                    "players would download {} for its page, after {} for the pages before it; \
                     all pages together can be at most {}",
                    mebibytes(page),
                    mebibytes(pages),
                    mebibytes(resource::ui::MAX_DOWNLOAD)
                ),
            );
            continue;
        }
        pages += page;
        for note in &bundle.manifest.notes {
            warn!("resource", "{name}: {note}");
        }
        taken.push(bundle);
    }
    Loaded {
        bundles: taken,
        failed: failed.into_iter().collect(),
    }
}

/// One loading of resources: a depth-first walk over their dependencies.
struct Loader<'a> {
    folders: Folders,
    assets: &'a Assets,
    /// What loaded, by name.
    bundles: BTreeMap<String, Bundle>,
    /// The names that loaded, each after its dependencies.
    order: Vec<String>,
    /// What did not load, and why.
    failed: BTreeMap<String, String>,
    /// The names being loaded, outermost first: a name met again here is a cycle.
    chain: Vec<String>,
}

impl Loader<'_> {
    /// Load `name` within the walk.
    fn visit(&mut self, name: &str) -> Result<(), LoadError> {
        resource::check_name(name)?;
        if self.bundles.contains_key(name) {
            return Ok(());
        }
        if let Some(reason) = self.failed.get(name) {
            return Err(LoadError::Again(reason.clone()));
        }
        if let Some(first) = self.chain.iter().position(|n| n == name) {
            let mut cycle = self.chain[first..].to_vec();
            cycle.push(name.to_owned());
            return Err(LoadError::Cycle(cycle));
        }
        self.chain.push(name.to_owned());
        let loaded = self.load_one(name);
        self.chain.pop();
        if let Err(error) = &loaded {
            self.failed.insert(name.to_owned(), error.to_string());
        }
        loaded
    }

    /// Load `name` from its asset or folder, its dependencies first.
    fn load_one(&mut self, name: &str) -> Result<(), LoadError> {
        if self.chain.len() > resource::MAX_RESOURCES || self.order.len() >= resource::MAX_RESOURCES
        {
            return Err(LoadError::Limit);
        }
        let source = match self.assets.get(name) {
            Some(files) => Source::Memory(files),
            None => {
                let (folder, shown) = self.folders.locate(name)?;
                Source::Folder(folder, shown)
            }
        };
        let text = source.manifest()?;
        let manifest = Manifest::parse(&text)?;
        for dependency in &manifest.dependencies {
            match self.visit(dependency) {
                Ok(()) => {}
                Err(cycle @ LoadError::Cycle(_)) => return Err(cycle),
                Err(error) => {
                    return Err(LoadError::Dependency {
                        name: dependency.clone(),
                        reason: error.to_string(),
                    });
                }
            }
        }
        let mut files = BTreeMap::new();
        for path in &manifest.files {
            if path == manifest::FILE {
                return Err(LoadError::ManifestListed("files"));
            }
            files.insert(path.clone(), source.read("files", path)?);
        }
        let ui = match &manifest.ui_page {
            Some(page) => {
                let scripts: BTreeSet<&String> = manifest.scripts.iter().collect();
                Some(load_ui(
                    &source,
                    page,
                    &manifest.ui_files,
                    &manifest.ui_sites,
                    &scripts,
                )?)
            }
            None => None,
        };
        files.insert(manifest::FILE.to_owned(), text);
        for path in &manifest.scripts {
            if path == manifest::FILE {
                return Err(LoadError::ManifestListed("scripts"));
            }
            files.insert(path.clone(), source.read("scripts", path)?);
        }
        // Players see a resource only through its page, so the page names its version.
        let version = match (&manifest.ui_page, &ui) {
            (Some(page), Some(ui)) => {
                resource::hash(format!("ui_page {page}\npage {}\n", ui.hash).as_bytes())
            }
            _ => resource::hash(b""),
        };
        let info = ResourceInfo {
            name: name.to_owned(),
            version_hash: version,
        };
        let bundle = Bundle {
            scripts: CachedResource {
                info: info.clone(),
                files,
            },
            info,
            manifest,
            ui,
        };
        self.bundles.insert(name.to_owned(), bundle);
        self.order.push(name.to_owned());
        Ok(())
    }
}
fn mebibytes(bytes: usize) -> String {
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}

/// A category's name: a folder name in brackets, such as `[core]` or `[my scripts]`.
pub(crate) fn is_category(name: &str) -> bool {
    name.len() > 2
        && name.len() <= 66
        && name.starts_with('[')
        && name.ends_with(']')
        && !name[1..name.len() - 1].contains(['[', ']', '/', '\\', '"', '\''])
        && !name.chars().any(char::is_control)
}

/// How deep categories may nest (`[a]/[b]/...`).
const CATEGORY_DEPTH: usize = 8;

/// What the resources folder holds: each resource folder by name, and each category with the
/// resources inside it. Read again every time resources load, so new folders are found.
#[derive(Default)]
pub(super) struct Index {
    /// Resource folders by name, relative to the resources folder. More than one: the name is
    /// taken twice, and neither can load until one is renamed.
    pub resources: BTreeMap<String, Vec<PathBuf>>,
    /// Categories (`[core]`) and the resources inside them, nested ones included, in the order
    /// of their paths. Two categories of the same name (`[a]/[misc]`, `[b]/[misc]`) are one.
    pub categories: BTreeMap<String, Vec<String>>,
}

impl Index {
    pub fn scan(root: &Path) -> Self {
        let mut index = Self::default();
        if let Ok(canonical) = root.canonicalize() {
            index.walk(&canonical, &canonical, Path::new(""), &mut Vec::new());
        }
        index
    }

    fn walk(&mut self, root: &Path, folder: &Path, relative: &Path, parents: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        let mut entries: Vec<_> = entries
            .flatten()
            .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
            .filter(|(name, path)| !name.starts_with('.') && path.is_dir())
            .collect();
        entries.sort();
        for (name, path) in entries {
            let inside = relative.join(&name);
            if is_category(&name) {
                // A category that leads outside the resources folder (a link) is not followed.
                if parents.len() >= CATEGORY_DEPTH
                    || !path.canonicalize().is_ok_and(|p| p.starts_with(root))
                {
                    continue;
                }
                self.categories.entry(name.clone()).or_default();
                parents.push(name);
                self.walk(root, &path, &inside, parents);
                parents.pop();
            } else {
                for category in parents.iter() {
                    let members = self.categories.entry(category.clone()).or_default();
                    if !members.contains(&name) {
                        members.push(name.clone());
                    }
                }
                self.resources.entry(name).or_default().push(inside);
            }
        }
    }

    /// The resources inside `category`, nested categories included.
    pub fn members(&self, category: &str) -> Option<&[String]> {
        self.categories.get(category).map(Vec::as_slice)
    }

    /// Names taken by more than one folder, with the folders.
    pub fn duplicates(&self) -> impl Iterator<Item = (&String, &Vec<PathBuf>)> {
        self.resources
            .iter()
            .filter(|(_, folders)| folders.len() > 1)
    }
}

/// The resources folder: as configured (for messages), as found on disk, and what is in it.
struct Folders {
    root: PathBuf,
    canonical: Option<PathBuf>,
    index: Index,
}

impl Folders {
    /// The folder of the resource called `name`: on disk, and as the owner knows it.
    fn locate(&self, name: &str) -> Result<(PathBuf, PathBuf), LoadError> {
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

enum Source<'a> {
    /// On disk, and as the owner knows it (for messages).
    Folder(PathBuf, PathBuf),
    Memory(&'a BTreeMap<String, Vec<u8>>),
}

impl Source<'_> {
    /// A file of the resource, named by the manifest's `list`.
    fn read(&self, list: &'static str, path: &str) -> Result<Vec<u8>, LoadError> {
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
    fn read_limited(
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
    fn list(&self) -> Result<Vec<String>, LoadError> {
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
    fn shown(&self) -> String {
        match self {
            Source::Folder(_, shown) => shown.display().to_string(),
            Source::Memory(_) => "the portal's copy of this asset".into(),
        }
    }

    fn manifest(&self) -> Result<Vec<u8>, LoadError> {
        match self {
            Source::Folder(folder, shown) if !folder.join(manifest::FILE).is_file() => {
                Err(LoadError::NoManifest(shown.clone()))
            }
            _ => self.read("manifest", manifest::FILE),
        }
    }
}

/// The page of a resource: `page` and everything `patterns` (its `files`) name.
fn load_ui(
    source: &Source,
    page: &str,
    patterns: &[String],
    sites: &[String],
    server_files: &BTreeSet<&String>,
) -> Result<Ui, LoadError> {
    use resource::ui;
    let listed = source.list()?;
    let mut paths = BTreeSet::new();
    for pattern in patterns {
        if ui::is_glob(pattern) {
            let before = paths.len();
            paths.extend(
                listed
                    .iter()
                    .filter(|path| ui::glob(pattern, path) && ui::check_path(path).is_ok())
                    .cloned(),
            );
            if paths.len() == before && !listed.iter().any(|path| ui::glob(pattern, path)) {
                return Err(LoadError::NoMatch(pattern.clone()));
            }
        } else {
            paths.insert(pattern.clone());
        }
    }
    if !listed.iter().any(|path| path == page) {
        return Err(LoadError::NoPage {
            page: page.into(),
            folder: source.shown(),
        });
    }
    // The page need not be in `files` too: naming it once is enough.
    paths.insert(page.to_owned());
    // A pattern never hands players the server's scripts or the manifest.
    paths.retain(|path| !server_files.contains(path) && path != manifest::FILE);
    if paths.len() > ui::MAX_FILES {
        return Err(LoadError::PageFiles(paths.len()));
    }
    let mut files = BTreeMap::new();
    let mut total = 0usize;
    for path in paths {
        let bytes = source.read_limited("files", &path, ui::MAX_FILE)?;
        total += bytes.len();
        if total > ui::MAX_BUNDLE {
            return Err(LoadError::PageSize(total));
        }
        files.insert(path, bytes);
    }
    let mut index = ui::UiIndex::build(page, &files)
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

/// Every file under `folder`, as paths with `/`, links and dot-folders left out.
fn walk(folder: &Path, relative: &str, depth: usize, output: &mut Vec<String>) {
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
            if depth < 16 {
                walk(&entry.path(), &path, depth + 1, output);
            }
        } else if output.len() < 65_536 {
            output.push(path);
        }
    }
}

/// A file of the resource named by the manifest's `list`: at most [`resource::MAX_FILE`].
fn read(location: (&Path, &Path), list: &'static str, path: &str) -> Result<Vec<u8>, LoadError> {
    read_limited(location, list, path, resource::MAX_FILE).map_err(|error| match error {
        LoadError::PageFileTooBig { path, size } => LoadError::TooBig { path, size },
        other => other,
    })
}

/// `path` inside the resource's `folder` (on disk, canonical; `shown` as the owner knows it),
/// at most `limit` bytes: never more than one byte past it is read.
fn read_limited(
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
    fn a_file_too_large_is_refused_without_reading_it_all() {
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
        page.set_len(u64::try_from(resource::ui::MAX_FILE).unwrap() * 4)
            .unwrap();
        let canonical = folder.canonicalize().unwrap();
        let location = (canonical.as_path(), folder.as_path());
        let script = read(location, "scripts", "big.lua")
            .unwrap_err()
            .to_string();
        let page = read_limited(location, "files", "big.png", resource::ui::MAX_FILE)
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
}
