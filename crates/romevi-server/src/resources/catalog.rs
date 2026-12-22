// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::assets::{
    problems::ScanProblem,
    scan::{Scan, ScannedFile},
};
use romevi_script::manifest::{self, Manifest, ManifestError};
use romevi_session::nui;
use romevi_session::resource::{self, NameProblem, ResourceInfo, cache::CachedResource};
mod files;
mod index;
mod movies;

use files::{Folders, Pages, Source, load_page};
pub(super) use index::Index;
use std::{
    collections::{BTreeMap, BTreeSet},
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
    /// Its streamed assets (its `stream/` folder and `data_files`), checked and hashed.
    pub streamed: Vec<ScannedFile>,
}

/// A resource's page as players download it: the index, and every file by its hash.
pub(super) struct Ui {
    pub index: nui::UiIndex,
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
        mebibytes(nui::MAX_FILE)
    )]
    PageFileTooBig { path: String, size: usize },
    #[error(
        "`{key}` is {page}, which does not exist in {folder}; build the page first if it \
         comes from a bundler (npm run build), and name the built index.html"
    )]
    NoPage {
        key: &'static str,
        page: String,
        folder: String,
    },
    #[error("in `files`, `{0}` matches no file of the resource; the page would miss it")]
    NoMatch(String),
    #[error("its page has {0} files; a page has at most {max}", max = nui::MAX_FILES)]
    PageFiles(usize),
    #[error(
        "its page weighs {}; a page can be at most {}",
        mebibytes(*.0),
        mebibytes(nui::MAX_BUNDLE)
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
    #[error("{0}")]
    Movie(String),
    #[error("{0}")]
    Assets(ScanProblem),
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

/// [`load_with_assets`] without portal assets, with the default rules for streamed assets.
#[cfg(test)]
pub(super) fn load_selected(root: &Path, names: &[String]) -> Loaded {
    let mut hashes = super::assets::hash_cache::HashCache::default();
    let mut scan = Scan {
        rules: super::assets::Rules::default(),
        cache: &mut hashes,
    };
    load_with_assets(root, names, &Assets::new(), &mut scan)
}

/// Loads the resources `names` (resource names and categories), their dependencies first, from
/// the portal's `assets` or the resources folder `root`, their streamed assets checked by `scan`.
/// Never fails: what cannot load is in [`Loaded::failed`], with why.
pub(super) fn load_with_assets(
    root: &Path,
    names: &[String],
    assets: &Assets,
    scan: &mut Scan<'_>,
) -> Loaded {
    let index = Index::scan(root);
    let mut loader = Loader {
        folders: Folders {
            root: root.to_path_buf(),
            canonical: root.canonicalize().ok(),
            index,
        },
        assets,
        scan,
        bundles: BTreeMap::new(),
        order: Vec::new(),
        failed: BTreeMap::new(),
        chain: Vec::new(),
    };
    let wanted = wanted(&mut loader, root, names);
    for name in &wanted {
        if let Err(error) = loader.visit(name) {
            loader
                .failed
                .entry(name.clone())
                .or_insert_with(|| error.to_string());
        }
    }
    let Loader {
        bundles,
        order,
        failed,
        ..
    } = loader;
    take_in_order(bundles, order, failed)
}

/// The resources `names` asks for, each once, its categories' members in their place; a
/// category that does not exist goes to the loader's failures.
fn wanted(loader: &mut Loader<'_, '_>, root: &Path, names: &[String]) -> Vec<String> {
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
    wanted
}

/// The loaded bundles in start order, each taken once its dependencies were and while all
/// pages together stay within what players download; the rest fail, with why.
fn take_in_order(
    mut bundles: BTreeMap<String, Bundle>,
    order: Vec<String>,
    mut failed: BTreeMap<String, String>,
) -> Loaded {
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
            .find(|dependency| !taken.iter().any(|loaded| loaded.info.name == **dependency))
        {
            failed.insert(
                name,
                format!("it depends on `{dependency}`, which did not load"),
            );
            continue;
        }
        let page = bundle.ui.as_ref().map_or(0, |ui| ui.index.size());
        if pages + page > nui::MAX_DOWNLOAD {
            failed.insert(
                name,
                format!(
                    "players would download {} for its page, after {} for the pages before it; \
                     all pages together can be at most {}",
                    mebibytes(page),
                    mebibytes(pages),
                    mebibytes(nui::MAX_DOWNLOAD)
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
struct Loader<'a, 'b> {
    folders: Folders,
    assets: &'a Assets,
    scan: &'a mut Scan<'b>,
    /// What loaded, by name.
    bundles: BTreeMap<String, Bundle>,
    /// The names that loaded, each after its dependencies.
    order: Vec<String>,
    /// What did not load, and why.
    failed: BTreeMap<String, String>,
    /// The names being loaded, outermost first: a name met again here is a cycle.
    chain: Vec<String>,
}

impl Loader<'_, '_> {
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
        self.load_dependencies(&manifest)?;
        let (files, ui) = read_listed(&source, &manifest, text)?;
        let streamed = self.streamed(&source, &manifest)?;
        let movies = movies::read(&source, &manifest)?;
        let info = ResourceInfo {
            name: name.to_owned(),
            version_hash: version_of(&manifest, ui.as_ref(), &streamed, &movies),
        };
        let bundle = Bundle {
            scripts: CachedResource {
                info: info.clone(),
                files,
            },
            info,
            manifest,
            ui,
            streamed,
        };
        self.bundles.insert(name.to_owned(), bundle);
        self.order.push(name.to_owned());
        Ok(())
    }

    /// The resource's streamed assets: read from its folder; the portal's copies stream none.
    fn streamed(
        &mut self,
        source: &Source,
        manifest: &Manifest,
    ) -> Result<Vec<ScannedFile>, LoadError> {
        match source {
            Source::Folder(folder, _) => self
                .scan
                .resource(folder, manifest)
                .map_err(LoadError::Assets),
            Source::Memory(files) => {
                let streams = files
                    .keys()
                    .any(|path| path.starts_with(romevi_session::assets::name::STREAM_FOLDER));
                if streams || !manifest.data_files.is_empty() || !manifest.replace.is_empty() {
                    return Err(LoadError::Assets(ScanProblem::Memory));
                }
                Ok(Vec::new())
            }
        }
    }

    /// Load what `manifest` depends on first.
    fn load_dependencies(&mut self, manifest: &Manifest) -> Result<(), LoadError> {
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
        Ok(())
    }
}

/// A resource's files by path.
type Files = BTreeMap<String, Vec<u8>>;

/// The files and scripts `manifest` lists, with the manifest's own `text`, and its page.
fn read_listed(
    source: &Source,
    manifest: &Manifest,
    text: Vec<u8>,
) -> Result<(Files, Option<Ui>), LoadError> {
    let mut files = BTreeMap::new();
    for path in &manifest.files {
        if path == manifest::FILE {
            return Err(LoadError::ManifestListed("files"));
        }
        files.insert(path.clone(), source.read("files", path)?);
    }
    let shown = manifest.ui_page.is_some() || !manifest.dui_pages.is_empty();
    let ui = if shown || !manifest.gfx_movies.is_empty() {
        let scripts: BTreeSet<&String> = manifest.scripts.iter().collect();
        let pages = Pages {
            page: manifest.ui_page.as_deref(),
            dui_pages: &manifest.dui_pages,
            gfx_movies: &manifest.gfx_movies,
        };
        Some(load_page(
            source,
            pages,
            &manifest.ui_files,
            &manifest.ui_sites,
            &scripts,
        )?)
    } else {
        None
    };
    files.insert(manifest::FILE.to_owned(), text);
    for path in &manifest.scripts {
        if path == manifest::FILE {
            return Err(LoadError::ManifestListed("scripts"));
        }
        files.insert(path.clone(), source.read("scripts", path)?);
    }
    // Map files are read by the server's `Map` (romevi-script/src/api/map.lua) alone.
    for path in &manifest.maps {
        files.insert(path.clone(), source.read("maps", path)?);
    }
    Ok((files, ui))
}

/// A resource's version. Players see a resource through its pages and its streamed assets, so
/// they name it: a changed page or asset is a changed resource. A resource with only a page
/// over the screen keeps the version it always had. Its game movies name it too.
fn version_of(
    manifest: &Manifest,
    ui: Option<&Ui>,
    streamed: &[ScannedFile],
    movies: &[(String, String)],
) -> String {
    let mut text = String::new();
    if let Some(ui) = ui {
        if let Some(page) = &manifest.ui_page {
            text.push_str(&format!("ui_page {page}\n"));
        }
        for page in &manifest.dui_pages {
            text.push_str(&format!("dui_page {page}\n"));
        }
        text.push_str(&format!("page {}\n", ui.hash));
    }
    for scanned in streamed {
        text.push_str(&format!(
            "asset {} {}\n",
            scanned.file.path, scanned.file.hash
        ));
    }
    for (path, hash) in movies {
        text.push_str(&format!("gfx_movie {path} {hash}\n"));
    }
    resource::hash(text.as_bytes())
}

/// Bytes in a MiB, for the sizes a resource's owner is told.
pub(super) const BYTES_IN_MIB: f64 = 1024.0 * 1024.0;

/// `bytes` in MiB, one decimal.
fn mebibytes(bytes: usize) -> String {
    format!("{:.1} MiB", bytes as f64 / BYTES_IN_MIB)
}

pub(crate) use crate::config::is_category;
