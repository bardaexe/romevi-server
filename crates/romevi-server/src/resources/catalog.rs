use romevi_script::manifest::{self, Manifest, ManifestError};
use romevi_session::resource::{
    self, FileEntry, NameProblem, ResourceInfo,
    cache::{CachedResource, version_hash},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub(super) struct Bundle {
    pub scripts: CachedResource,
    pub client: CachedResource,
    pub manifest: Manifest,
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
    #[error("{} has no manifest.lua{}", .0.display(), no_manifest_advice(*.1))]
    NoManifest(PathBuf, bool),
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
        "{0} is a server script and also listed for players to download; server scripts are \
         never sent to players, so list it in one place only"
    )]
    ServerFileShared(String),
    #[error("`{0}` lists manifest.lua; leave it out: the server makes the players' copy itself")]
    ManifestListed(&'static str),
    #[error(
        "its {0} files for players have too many or too long names to send in one list; use \
         fewer files or shorter names"
    )]
    FileList(usize),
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

fn no_manifest_advice(fxmanifest: bool) -> &'static str {
    if fxmanifest {
        "; it has FiveM's fxmanifest.lua instead: convert the resource with \
         tools/convert-fivem.py, or rename the file to manifest.lua and check what the server \
         reports about it"
    } else {
        "; every resource needs one, listing its scripts (server_script 'server.lua')"
    }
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

/// Loads the resources server.cfg starts (`ensure`), their dependencies first.
#[cfg(test)]
pub(super) fn load_selected(root: &Path, names: &[String]) -> Loaded {
    load_with_assets(root, names, &Assets::new())
}

/// As `load_selected`, looking for each name among `assets` before the folders in `root`.
///
/// A resource that cannot load (a missing folder or file, a bad manifest, a dependency that
/// failed, the download limit) is left out and reported; it never stops the others.
///
/// A category (`[core]`, a folder whose name is in brackets) stands for every resource inside
/// it, nested categories included.
pub(super) fn load_with_assets(root: &Path, names: &[String], assets: &Assets) -> Loaded {
    let folders = Folders {
        root: root.to_path_buf(),
        canonical: root.canonicalize().ok(),
        index: Index::scan(root),
    };
    let mut bundles = BTreeMap::new();
    let mut order = Vec::new();
    let mut failed = BTreeMap::new();
    let mut expanded: Vec<String> = Vec::new();
    for name in names {
        if is_category(name) {
            match folders.index.members(name) {
                Some(members) => expanded.extend(members.iter().cloned()),
                None => {
                    let error = LoadError::NoCategory {
                        name: name.clone(),
                        root: root.to_path_buf(),
                    };
                    failed.insert(name.clone(), error.to_string());
                }
            }
        } else {
            expanded.push(name.clone());
        }
    }
    let mut seen = BTreeSet::new();
    expanded.retain(|name| seen.insert(name.clone()));
    for name in &expanded {
        let mut visiting = Vec::new();
        if let Err(error) = visit(
            (&folders, assets, name),
            (&mut bundles, &mut order),
            &mut visiting,
            &mut failed,
        ) {
            failed
                .entry(name.clone())
                .or_insert_with(|| error.to_string());
        }
    }
    let mut loaded = Loaded::default();
    let mut download = 0usize;
    for name in order {
        let Some(bundle) = bundles.remove(&name) else {
            continue;
        };
        if let Some(dependency) = bundle
            .manifest
            .dependencies
            .iter()
            .find(|d| failed.contains_key(*d))
        {
            failed.insert(
                name,
                format!("it depends on `{dependency}`, which did not load"),
            );
            continue;
        }
        let size: usize = bundle.client.files.values().map(Vec::len).sum();
        if download + size > resource::MAX_DOWNLOAD {
            failed.insert(
                name,
                format!(
                    "players would download {} with it, after {} for the resources before it; \
                     all resources together can be at most 8 MiB",
                    mebibytes(size),
                    mebibytes(download)
                ),
            );
            continue;
        }
        download += size;
        for note in &bundle.manifest.notes {
            warn!("resource", "{name}: {note}");
        }
        loaded.bundles.push(bundle);
    }
    loaded.failed = failed.into_iter().collect();
    loaded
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

    fn manifest(&self) -> Result<Vec<u8>, LoadError> {
        match self {
            Source::Folder(folder, shown) if !folder.join(manifest::FILE).is_file() => Err(
                LoadError::NoManifest(shown.clone(), folder.join("fxmanifest.lua").is_file()),
            ),
            _ => self.read("manifest", manifest::FILE),
        }
    }
}

fn visit(
    location: (&Folders, &Assets, &str),
    output: (&mut BTreeMap<String, Bundle>, &mut Vec<String>),
    visiting: &mut Vec<String>,
    failed: &mut BTreeMap<String, String>,
) -> Result<(), LoadError> {
    let (_, _, name) = location;
    resource::check_name(name)?;
    if output.0.contains_key(name) {
        return Ok(());
    }
    if let Some(reason) = failed.get(name) {
        return Err(LoadError::Again(reason.clone()));
    }
    if let Some(at) = visiting.iter().position(|n| n == name) {
        let mut cycle = visiting[at..].to_vec();
        cycle.push(name.into());
        return Err(LoadError::Cycle(cycle));
    }
    visiting.push(name.into());
    let result = load_one(location, output, visiting, failed);
    visiting.pop();
    if let Err(error) = &result {
        failed.insert(name.into(), error.to_string());
    }
    result
}

fn load_one(
    location: (&Folders, &Assets, &str),
    output: (&mut BTreeMap<String, Bundle>, &mut Vec<String>),
    visiting: &mut Vec<String>,
    failed: &mut BTreeMap<String, String>,
) -> Result<(), LoadError> {
    let (folders, assets, name) = location;
    if visiting.len() > resource::MAX_RESOURCES || output.0.len() >= resource::MAX_RESOURCES {
        return Err(LoadError::Limit);
    }
    let folder = match assets.get(name) {
        Some(files) => Source::Memory(files),
        None => {
            let (folder, shown) = folders.locate(name)?;
            Source::Folder(folder, shown)
        }
    };
    let source = folder.manifest()?;
    let manifest = Manifest::parse(&source)?;
    for dependency in &manifest.dependencies {
        match visit(
            (folders, assets, dependency),
            (output.0, output.1),
            visiting,
            failed,
        ) {
            Ok(()) => {}
            Err(LoadError::Cycle(cycle)) => return Err(LoadError::Cycle(cycle)),
            Err(error) => {
                return Err(LoadError::Dependency {
                    name: dependency.clone(),
                    reason: error.to_string(),
                });
            }
        }
    }
    let mut all = BTreeMap::new();
    let mut client = BTreeMap::new();
    let server_files: BTreeSet<_> = manifest.server_scripts.iter().collect();
    for (list, paths) in [
        ("client_scripts", &manifest.client_scripts),
        ("shared_scripts", &manifest.shared_scripts),
        ("files", &manifest.files),
    ] {
        for path in paths {
            if server_files.contains(path) {
                return Err(LoadError::ServerFileShared(path.clone()));
            }
            if path == manifest::FILE {
                return Err(LoadError::ManifestListed(list));
            }
            client.insert(path.clone(), folder.read(list, path)?);
        }
    }
    client.insert(
        manifest::FILE.into(),
        manifest.client_manifest().map_err(|error| {
            LoadError::Again(format!(
                "the players' copy of the manifest could not be made: {error}"
            ))
        })?,
    );
    all.extend(client.clone());
    all.insert(manifest::FILE.into(), source);
    for path in &manifest.server_scripts {
        if path == manifest::FILE {
            return Err(LoadError::ManifestListed("server_scripts"));
        }
        all.insert(path.clone(), folder.read("server_scripts", path)?);
    }
    let client = CachedResource {
        info: ResourceInfo {
            name: name.into(),
            version_hash: version_hash(&client),
        },
        files: client,
    };
    let scripts = CachedResource {
        info: client.info.clone(),
        files: all,
    };
    // Both metadata replies must fit one bounded TCP frame.
    let metadata = file_frame(&client);
    if metadata.len() > romevi_session::FRAME_LIMIT {
        return Err(LoadError::FileList(client.files.len()));
    }
    output.0.insert(
        name.into(),
        Bundle {
            scripts,
            client,
            manifest,
        },
    );
    output.1.push(name.into());
    Ok(())
}

fn read(
    (folder, shown): (&Path, &Path),
    list: &'static str,
    path: &str,
) -> Result<Vec<u8>, LoadError> {
    let missing = || LoadError::Missing {
        list,
        path: path.into(),
        folder: shown.display().to_string(),
    };
    let file = folder.join(path);
    if !file.is_file() {
        return Err(missing());
    }
    let file = file.canonicalize().map_err(|_| missing())?;
    if !file.starts_with(folder) {
        return Err(LoadError::Escapes(shown.join(path)));
    }
    let unreadable = |error| LoadError::Unreadable {
        path: path.into(),
        error,
    };
    let mut bytes = Vec::new();
    fs::File::open(file)
        .map_err(unreadable)?
        .take(u64::try_from(resource::MAX_FILE + 1).unwrap_or(u64::MAX))
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() > resource::MAX_FILE {
        let size = fs::metadata(folder.join(path)).map_or(bytes.len(), |m| {
            usize::try_from(m.len()).unwrap_or(usize::MAX)
        });
        return Err(LoadError::TooBig {
            path: path.into(),
            size,
        });
    }
    Ok(bytes)
}

pub(super) fn file_frame(bundle: &CachedResource) -> String {
    let mut frame = format!("FILES {}", bundle.files.len());
    for entry in entries(bundle) {
        frame.push_str(&format!(" {}:{}:{}", entry.path, entry.size, entry.hash));
    }
    frame
}

pub(super) fn entries(bundle: &CachedResource) -> Vec<FileEntry> {
    bundle
        .files
        .iter()
        .map(|(path, bytes)| FileEntry {
            path: path.clone(),
            size: bytes.len(),
            hash: resource::hash(bytes),
        })
        .collect()
}
