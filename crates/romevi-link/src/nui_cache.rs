// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Pages kept on the player's disk: every file under its content hash, shared by all the
//! resources of a server, downloaded once.
use romevi_session::nui::{self, UiEntry, UiIndex};
use romevi_session::resource::{hash, validate_hash, validate_name};
use romevi_session::{Duplex, Error, Files};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// The pages of one server, by resource.
#[derive(Clone)]
pub struct UiCache {
    root: PathBuf,
}

/// A page ready to show: its index, and where its files are.
#[derive(Clone, Debug)]
pub struct Page {
    pub resource: String,
    /// The hash of the index: a new one is a new version of the page.
    pub version: String,
    pub index: UiIndex,
    root: PathBuf,
}

impl Page {
    /// A page whose files are already under `root` by hash (another process downloaded them).
    pub fn open(root: &Path, resource: &str, version: &str, index: UiIndex) -> Self {
        Self {
            resource: resource.to_owned(),
            version: version.to_owned(),
            index,
            root: root.to_path_buf(),
        }
    }

    /// Where the page's files are, each under its hash.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The bytes of the file a page asks for by path, checked against the index.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let file = self.index.file(path)?;
        let bytes = fs::read(self.root.join(&file.hash)).ok()?;
        (bytes.len() == file.size && hash(&bytes) == file.hash).then_some(bytes)
    }
}

/// What is left to download for a page, a piece at a time (on the files stream, which never
/// holds up the game's own traffic).
pub struct Download {
    resource: String,
    entry: UiEntry,
    index: Option<UiIndex>,
    /// The blob being fetched: its hash, size and the bytes so far.
    current: Option<(String, usize, Vec<u8>)>,
    missing: Vec<(String, usize)>,
}

impl UiCache {
    /// The pages cache of `server` under the player's `home`: `server-pages/<hash of server>`,
    /// made if it is missing. It is a folder of its own, beside any other cache.
    pub fn new(home: &Path, server: &str) -> Result<Self, Error> {
        let root = home.join("server-pages").join(hash(server.as_bytes()));
        fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    fn blob(&self, hash_: &str, size: usize) -> Option<Vec<u8>> {
        let path = self.root.join(hash_);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file() || meta.len() != size as u64 {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        (hash(&bytes) == hash_).then_some(bytes)
    }

    fn store(&self, hash_: &str, bytes: &[u8]) -> Result<(), Error> {
        validate_hash(hash_)?;
        // Written beside and renamed, so a page never reads half a file.
        let partial = self.root.join(format!("{hash_}.part"));
        fs::write(&partial, bytes)?;
        fs::rename(&partial, self.root.join(hash_))?;
        Ok(())
    }

    /// Start bringing `resource`'s page, as the server's `UI` answer names it, up to date.
    pub fn begin(&self, resource: &str, entry: UiEntry) -> Result<Download, Error> {
        validate_name(resource)?;
        validate_hash(&entry.hash)?;
        let mut download = Download {
            resource: resource.to_owned(),
            entry,
            index: None,
            current: None,
            missing: Vec::new(),
        };
        if let Some(bytes) = self.blob(&download.entry.hash, download.entry.size) {
            self.indexed(&mut download, &bytes)?;
        }
        Ok(download)
    }

    fn indexed(&self, download: &mut Download, bytes: &[u8]) -> Result<(), Error> {
        let index = UiIndex::parse(bytes)?;
        let mut wanted = BTreeSet::new();
        download.missing = index
            .files
            .iter()
            .filter(|file| wanted.insert(file.hash.clone()))
            .filter(|file| self.blob(&file.hash, file.size).is_none())
            .map(|file| (file.hash.clone(), file.size))
            .collect();
        download.index = Some(index);
        Ok(())
    }

    /// Fetch one more piece. `Some(page)` once nothing is left.
    pub fn step<S: Duplex>(
        &self,
        download: &mut Download,
        files: &mut Files<S>,
    ) -> Result<Option<Page>, Error> {
        let (hash_, size, mut bytes) = match download.current.take() {
            Some(current) => current,
            None if download.index.is_none() => {
                (download.entry.hash.clone(), download.entry.size, Vec::new())
            }
            None => match download.missing.pop() {
                Some((hash_, size)) => (hash_, size, Vec::new()),
                None => return Ok(Some(self.page(download)?)),
            },
        };
        if size > 0 {
            let chunk = files.blob_chunk(&hash_, size, bytes.len())?;
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() < size {
            download.current = Some((hash_, size, bytes));
            return Ok(None);
        }
        if hash(&bytes) != hash_ {
            return Err(Error::BadFrame);
        }
        self.store(&hash_, &bytes)?;
        if download.index.is_none() {
            self.indexed(download, &bytes)?;
        }
        if download.missing.is_empty() {
            return Ok(Some(self.page(download)?));
        }
        Ok(None)
    }

    fn page(&self, download: &Download) -> Result<Page, Error> {
        Ok(Page {
            resource: download.resource.clone(),
            version: download.entry.hash.clone(),
            index: download.index.clone().ok_or(Error::BadFrame)?,
            root: self.root.clone(),
        })
    }

    /// Bring a page up to date in one go (tests, tools).
    pub fn sync<S: Duplex>(
        &self,
        files: &mut Files<S>,
        resource: &str,
    ) -> Result<Option<Page>, Error> {
        let Some(entry) = files.ui(resource)? else {
            return Ok(None);
        };
        let mut download = self.begin(resource, entry)?;
        loop {
            if let Some(page) = self.step(&mut download, files)? {
                return Ok(Some(page));
            }
        }
    }

    /// Delete every file no page in `pages` uses.
    pub fn prune(&self, pages: &[&Page]) -> Result<(), Error> {
        let mut keep: BTreeMap<&str, ()> = BTreeMap::new();
        for page in pages {
            keep.insert(&page.version, ());
            for file in &page.index.files {
                keep.insert(&file.hash, ());
            }
        }
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let ours = validate_hash(&name).is_ok() || name.ends_with(".part");
            if entry.file_type()?.is_file() && ours && !keep.contains_key(name.as_ref()) {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

impl Download {
    /// How many files are still to fetch (the index counts as one until it is read).
    pub fn left(&self) -> usize {
        self.missing.len()
            + usize::from(self.current.is_some())
            + usize::from(self.index.is_none() && self.current.is_none())
    }
}

/// Every byte a page would download: for a progress line.
pub fn size(index: &UiIndex) -> usize {
    nui::UiIndex::size(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_server_has_a_folder_of_its_own() {
        let home = std::env::temp_dir().join(format!(
            "romevi-ui-cache-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let one = UiCache::new(&home, "127.0.0.1:46060").unwrap();
        let two = UiCache::new(&home, "play.example.com:46060").unwrap();
        let expected = home
            .join("server-pages")
            .join(hash("127.0.0.1:46060".as_bytes()));
        assert_eq!(one.root, expected);
        assert!(expected.is_dir());
        assert!(two.root.is_dir());
        assert_ne!(one.root, two.root);
        // Opening it again keeps the same folder.
        assert_eq!(
            UiCache::new(&home, "127.0.0.1:46060").unwrap().root,
            expected
        );
        fs::remove_dir_all(&home).unwrap();
    }
}
