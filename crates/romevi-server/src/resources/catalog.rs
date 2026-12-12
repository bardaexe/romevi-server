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
    #[error("there is no folder called `{name}` in {}", .root.display())]
    NotFound { name: String, root: PathBuf },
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
pub(super) fn load_with_assets(root: &Path, names: &[String], assets: &Assets) -> Loaded {
    let folders = Folders {
        root: root.to_path_buf(),
        canonical: root.canonicalize().ok(),
    };
    let mut bundles = BTreeMap::new();
    let mut order = Vec::new();
    let mut failed = BTreeMap::new();
    for name in names {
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

/// The resources folder: as configured (for messages) and as found on disk.
struct Folders {
    root: PathBuf,
    canonical: Option<PathBuf>,
}

impl Folders {
    /// The folder of the resource called `name`: on disk, and as the owner knows it.
    fn locate(&self, name: &str) -> Result<(PathBuf, PathBuf), LoadError> {
        let root = self
            .canonical
            .as_deref()
            .ok_or_else(|| LoadError::NoResources(self.root.clone()))?;
        let folder = root.join(name);
        if !folder.is_dir() {
            return Err(LoadError::NotFound {
                name: name.into(),
                root: self.root.clone(),
            });
        }
        let folder = folder
            .canonicalize()
            .map_err(|_| LoadError::Escapes(self.root.join(name)))?;
        if !folder.starts_with(root) {
            return Err(LoadError::Escapes(self.root.join(name)));
        }
        Ok((folder, self.root.join(name)))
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
