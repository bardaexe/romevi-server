use anyhow::{Context, bail};
use romevi_script::manifest::Manifest;
use romevi_session::resource::{
    self, FileEntry, ResourceInfo,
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
    let root = root.canonicalize().ok();
    let mut bundles = BTreeMap::new();
    let mut order = Vec::new();
    let mut failed = BTreeMap::new();
    for name in names {
        let mut visiting = BTreeSet::new();
        if let Err(error) = visit(
            (root.as_deref(), assets, name),
            (&mut bundles, &mut order),
            &mut visiting,
            &mut failed,
        ) {
            failed
                .entry(name.clone())
                .or_insert_with(|| format!("{error:#}"));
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
            failed.insert(name, format!("its dependency {dependency} did not load"));
            continue;
        }
        let size: usize = bundle.client.files.values().map(Vec::len).sum();
        if download + size > resource::MAX_DOWNLOAD {
            failed.insert(name, "client downloads would exceed 8 MiB".into());
            continue;
        }
        download += size;
        loaded.bundles.push(bundle);
    }
    loaded.failed = failed.into_iter().collect();
    loaded
}

enum Source<'a> {
    Folder(PathBuf),
    Memory(&'a BTreeMap<String, Vec<u8>>),
}

impl Source<'_> {
    fn read(&self, path: &str) -> anyhow::Result<Vec<u8>> {
        match self {
            Source::Folder(folder) => read(folder, path),
            Source::Memory(files) => {
                resource::validate_path(path)?;
                let bytes = files
                    .get(path)
                    .with_context(|| format!("reading resource file {path}"))?;
                if bytes.len() > resource::MAX_FILE {
                    bail!("resource file exceeds 1 MiB");
                }
                Ok(bytes.clone())
            }
        }
    }
}

fn visit(
    location: (Option<&Path>, &Assets, &str),
    output: (&mut BTreeMap<String, Bundle>, &mut Vec<String>),
    visiting: &mut BTreeSet<String>,
    failed: &mut BTreeMap<String, String>,
) -> anyhow::Result<()> {
    let (root, assets, name) = location;
    resource::validate_name(name)?;
    if output.0.contains_key(name) {
        return Ok(());
    }
    if let Some(reason) = failed.get(name) {
        bail!("{name} did not load: {reason}");
    }
    if !visiting.insert(name.into()) {
        bail!("resource dependency cycle: {name}");
    }
    let result = load_one((root, assets, name), output, visiting, failed);
    visiting.remove(name);
    if let Err(error) = &result {
        failed.insert(name.into(), format!("{error:#}"));
    }
    result
}

fn load_one(
    location: (Option<&Path>, &Assets, &str),
    output: (&mut BTreeMap<String, Bundle>, &mut Vec<String>),
    visiting: &mut BTreeSet<String>,
    failed: &mut BTreeMap<String, String>,
) -> anyhow::Result<()> {
    let (root, assets, name) = location;
    if visiting.len() > resource::MAX_RESOURCES || output.0.len() >= resource::MAX_RESOURCES {
        bail!("resource count limit");
    }
    let folder = match assets.get(name) {
        Some(files) => Source::Memory(files),
        None => {
            let root = root.context("the resources folder does not exist")?;
            let folder = root
                .join(name)
                .canonicalize()
                .with_context(|| format!("resource {name}"))?;
            if !folder.starts_with(root) {
                bail!("resource escapes root");
            }
            Source::Folder(folder)
        }
    };
    let source = folder.read("manifest.lua")?;
    let manifest = Manifest::parse(&source).with_context(|| format!("{name}/manifest.lua"))?;
    for dependency in &manifest.dependencies {
        visit(
            (root, assets, dependency),
            (output.0, output.1),
            visiting,
            failed,
        )
        .with_context(|| format!("dependency {dependency}"))?;
    }
    let mut all = BTreeMap::new();
    let mut client = BTreeMap::new();
    let server_files: BTreeSet<_> = manifest.server_scripts.iter().collect();
    for path in manifest
        .client_scripts
        .iter()
        .chain(&manifest.shared_scripts)
        .chain(&manifest.files)
    {
        if server_files.contains(path) {
            bail!("{name}: server script declared as downloadable: {path}");
        }
        if path == "manifest.lua" {
            bail!("manifest is generated by the host");
        }
        client.insert(path.clone(), folder.read(path)?);
    }
    client.insert("manifest.lua".into(), manifest.client_manifest()?);
    all.extend(client.clone());
    all.insert("manifest.lua".into(), source);
    for path in &manifest.server_scripts {
        all.insert(path.clone(), folder.read(path)?);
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
        bail!("{name}: FILES exceeds frame limit");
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

fn read(folder: &Path, path: &str) -> anyhow::Result<Vec<u8>> {
    resource::validate_path(path)?;
    let file = folder
        .join(path)
        .canonicalize()
        .with_context(|| format!("reading resource file {path}"))?;
    if !file.starts_with(folder) {
        bail!("resource file escapes its folder");
    }
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(u64::try_from(resource::MAX_FILE + 1)?)
        .read_to_end(&mut bytes)?;
    if bytes.len() > resource::MAX_FILE {
        bail!("resource file exceeds 1 MiB");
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
