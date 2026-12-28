// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The running resources' assets as the connections serve them: the asset index (in memory) and
//! every file by hash (read from disk a piece at a time, never held whole).

use super::scan::ScannedFile;
use romevi_session::Error;
use romevi_session::assets::limits::ASSET_CHUNK;
use romevi_session::assets::{AssetFile, AssetIndex, ResourceAssets};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::SystemTime,
};

/// One file as the connections serve it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Served {
    pub disk: PathBuf,
    pub size: u64,
    /// As it was when its resource started.
    pub modified: SystemTime,
}

/// What the server's mods change about it.
#[derive(Debug, Default)]
pub(crate) struct Extra {
    /// The hashes of files players fetch at their source and never here.
    pub withheld: BTreeSet<String>,
    /// Packages of programs, by hash: handed out, though no index lists them.
    pub packages: Vec<(String, Served)>,
}

/// What `ASSETS` and `ASSET` answer from.
#[derive(Debug, Default)]
pub(crate) struct Published {
    /// The index, as sent, and its hash; none when no running resource streams assets.
    encoded: Option<(Arc<Vec<u8>>, String)>,
    /// The index, for the scripts' questions.
    pub index: AssetIndex,
    files: BTreeMap<String, Served>,
    /// Files found changed on disk, each said once.
    changed: Mutex<BTreeSet<String>>,
}

impl Published {
    /// The assets of the running resources, in start order.
    pub(crate) fn build<'a>(
        running: impl IntoIterator<Item = (&'a str, &'a [ScannedFile])>,
        extra: Extra,
    ) -> Result<Self, Error> {
        let mut index = AssetIndex::default();
        let mut files: BTreeMap<String, Served> = extra.packages.into_iter().collect();
        for (name, scanned) in running {
            if scanned.is_empty() {
                continue;
            }
            index.resources.push(ResourceAssets {
                name: name.to_owned(),
                files: scanned.iter().map(|one| one.file.clone()).collect(),
            });
            for one in scanned {
                if extra.withheld.contains(&one.file.hash) {
                    continue;
                }
                files.insert(
                    one.file.hash.clone(),
                    Served {
                        disk: one.disk.clone(),
                        size: one.file.size,
                        modified: one.modified,
                    },
                );
            }
        }
        let encoded = if index.resources.is_empty() {
            None
        } else {
            let bytes = index.encode()?;
            let hash = romevi_session::resource::hash(&bytes);
            Some((Arc::new(bytes), hash))
        };
        Ok(Self {
            encoded,
            index,
            files,
            changed: Mutex::default(),
        })
    }

    /// What `ASSETS` answers: the index's size and hash, or `ASSETS 0 -`.
    pub(crate) fn frame(&self) -> String {
        match &self.encoded {
            Some((bytes, hash)) => format!("ASSETS {} {hash}", bytes.len()),
            None => "ASSETS 0 -".to_owned(),
        }
    }

    /// The index's hash, if there is one.
    pub(crate) fn version(&self) -> Option<&str> {
        self.encoded.as_ref().map(|(_, hash)| hash.as_str())
    }

    /// What `ASSET <hash> <offset>` answers: up to [`ASSET_CHUNK`] bytes of the index or of a
    /// file from `offset`. A file that changed on disk since its resource started is refused
    /// (and said once on the console): its resource must restart to publish it.
    pub(crate) fn piece(&self, hash: &str, offset: u64) -> Result<Vec<u8>, Error> {
        if let Some((bytes, index_hash)) = &self.encoded
            && index_hash == hash
        {
            let start = usize::try_from(offset).map_err(|_| Error::BadFrame)?;
            if start >= bytes.len() {
                return Err(Error::BadFrame);
            }
            let end = bytes.len().min(start + ASSET_CHUNK);
            return Ok(bytes[start..end].to_vec());
        }
        let served = self.files.get(hash).ok_or(Error::Resource)?;
        if offset >= served.size {
            return Err(Error::BadFrame);
        }
        let mut file = fs::File::open(&served.disk).map_err(|_| self.changed(hash, served))?;
        let meta = file.metadata().map_err(|_| self.changed(hash, served))?;
        if meta.len() != served.size || meta.modified().ok() != Some(served.modified) {
            return Err(self.changed(hash, served));
        }
        let length = (served.size - offset).min(ASSET_CHUNK as u64);
        let mut piece = vec![0u8; usize::try_from(length).map_err(|_| Error::BadFrame)?];
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut piece)?;
        Ok(piece)
    }

    /// A served file is no longer what was published: said once, refused every time.
    fn changed(&self, hash: &str, served: &Served) -> Error {
        if let Ok(mut said) = self.changed.lock()
            && said.insert(hash.to_owned())
        {
            warn!(
                "resource",
                "{} changed on disk while its resource runs; players get it after the resource \
                 restarts",
                served.disk.display()
            );
        }
        Error::Resource
    }

    /// The file a running resource streams under `name` (an asset's stem, any case, or a data
    /// file's game name), with its resource.
    pub(crate) fn find(&self, name: &str) -> Option<(&str, &AssetFile)> {
        let wanted = name.to_ascii_lowercase();
        self.index.files().find(|(_, file)| match &file.game_name {
            Some(game_name) => *game_name == wanted,
            None => romevi_session::assets::name::stem(file.leaf()) == wanted,
        })
    }
}
