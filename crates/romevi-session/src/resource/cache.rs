//! Hash-verified client bundles; filenames on disk are content hashes.
use super::*;
use crate::Connection;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub struct CachedResource {
    pub info: ResourceInfo,
    pub files: BTreeMap<String, Vec<u8>>,
}

pub struct Cache {
    root: PathBuf,
}

impl Cache {
    pub fn new(home: &Path, server: &str) -> Result<Self, Error> {
        let root = home.join("server-resources").join(hash(server.as_bytes()));
        directory(&root)?;
        Ok(Self { root })
    }

    pub fn sync(&self, connection: &mut Connection) -> Result<Vec<CachedResource>, Error> {
        self.sync_with(connection, |_, _| {})
    }
    pub fn sync_with(
        &self,
        connection: &mut Connection,
        mut progress: impl FnMut(&str, &str),
    ) -> Result<Vec<CachedResource>, Error> {
        progress("resources", "Requesting server resource catalog");
        let resources = connection.resources()?;
        let mut bundles = Vec::new();
        let mut total = 0usize;
        for info in resources {
            progress(&info.name, "Checking client resource manifest and files");
            let entries = connection.files(&info.name)?;
            total = total
                .checked_add(entries.iter().map(|f| f.size).sum::<usize>())
                .ok_or(Error::BadFrame)?;
            if total > MAX_DOWNLOAD {
                return Err(Error::BadFrame);
            }
            let folder = self.root.join(&info.name);
            directory(&folder)?;
            let mut files = BTreeMap::new();
            for entry in &entries {
                progress(
                    &info.name,
                    &format!("Verifying {} ({} bytes)", entry.path, entry.size),
                );
                let path = folder.join(&entry.hash);
                regular(&path)?;
                let bytes = match fs::read(&path) {
                    Ok(bytes) if bytes.len() == entry.size && hash(&bytes) == entry.hash => bytes,
                    Ok(_) => {
                        progress(&info.name, &format!("Downloading {}", entry.path));
                        self.download(connection, (&info.name, entry), &path)?
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        progress(&info.name, &format!("Downloading {}", entry.path));
                        self.download(connection, (&info.name, entry), &path)?
                    }
                    Err(error) => return Err(error.into()),
                };
                files.insert(entry.path.clone(), bytes);
            }
            if version_hash(&files) != info.version_hash {
                return Err(Error::BadFrame);
            }
            progress(
                &info.name,
                "Client bundle hash verified; queued for Lua startup",
            );
            for old in fs::read_dir(&folder)? {
                let old = old?;
                if old.file_type()?.is_file()
                    && !entries
                        .iter()
                        .any(|entry| old.file_name().to_str() == Some(&entry.hash))
                {
                    fs::remove_file(old.path())?;
                }
            }
            bundles.push(CachedResource { info, files });
        }
        for old in fs::read_dir(&self.root)? {
            let old = old?;
            if old.file_type()?.is_symlink() {
                return Err(Error::BadFrame);
            }
            if old.file_type()?.is_dir()
                && !bundles
                    .iter()
                    .any(|bundle| old.file_name().to_str() == Some(&bundle.info.name))
            {
                // Only delete the flat hash files this cache owns, never arbitrary trees.
                for file in fs::read_dir(old.path())? {
                    let file = file?;
                    if !file.file_type()?.is_file()
                        || validate_hash(&file.file_name().to_string_lossy()).is_err()
                    {
                        return Err(Error::BadFrame);
                    }
                    fs::remove_file(file.path())?;
                }
                fs::remove_dir(old.path())?;
            }
        }
        Ok(bundles)
    }

    fn download(
        &self,
        connection: &mut Connection,
        file: (&str, &FileEntry),
        path: &Path,
    ) -> Result<Vec<u8>, Error> {
        let bytes = connection.fetch(file.0, file.1)?;
        fs::write(path, &bytes)?;
        Ok(bytes)
    }
}

pub fn version_hash(files: &BTreeMap<String, Vec<u8>>) -> String {
    let mut body = String::new();
    for (path, bytes) in files {
        body.push_str(&format!("{path}:{}:{}\n", bytes.len(), hash(bytes)));
    }
    hash(body.as_bytes())
}

fn regular(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() || meta.file_type().is_symlink() => Err(Error::BadFrame),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn directory(path: &Path) -> Result<(), Error> {
    for parent in path.ancestors() {
        match fs::symlink_metadata(parent) {
            Ok(meta) if !meta.is_dir() || meta.file_type().is_symlink() => {
                return Err(Error::BadFrame);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    fs::create_dir_all(path)?;
    Ok(())
}
