// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The asset cache and fetch over the in-memory pipe: a server thread that answers `ASSETS` and
//! `ASSET` from a map of files, as a real one does.

use crate::asset_cache::{AssetCache, CacheError};
use crate::asset_fetch::{AssetFetch, FetchError, fetch_index};
use crate::memory;
use romevi_session::assets::limits::ASSET_CHUNK;
use romevi_session::assets::{AssetFile, AssetIndex, Kind, ResourceAssets};
use romevi_session::resource::hash;
use romevi_session::{Files, VERSION, Wire};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

fn home(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "romevi-asset-cache-{name}-{}-{:?}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&path);
    path
}

fn index_of(files: &[(&str, &[u8])]) -> AssetIndex {
    AssetIndex {
        resources: vec![ResourceAssets {
            name: "garage".into(),
            files: files
                .iter()
                .map(|(path, bytes)| AssetFile {
                    path: format!("stream/{path}"),
                    kind: Kind::Texture,
                    size: bytes.len() as u64,
                    hash: hash(bytes),
                    replace: false,
                    game_name: None,
                })
                .collect(),
        }],
    }
}

/// A server on the other end of a pipe: answers `ASSETS` with `index` and `ASSET` from
/// `served` (by hash, which may hold other bytes than the index says), for `requests`
/// requests, recording each `ASSET` offset asked.
fn serve(
    index: &AssetIndex,
    served: BTreeMap<String, Vec<u8>>,
    requests: usize,
) -> (
    Files<memory::Pipe>,
    std::thread::JoinHandle<Vec<(String, u64)>>,
) {
    let (ours, theirs) = memory::pipe();
    let encoded = index.encode().unwrap();
    let index_hash = hash(&encoded);
    let side = std::thread::spawn(move || {
        let mut wire = Wire::over(theirs).unwrap();
        assert_eq!(wire.read().unwrap(), format!("FILES {VERSION}"));
        wire.write("FILES").unwrap();
        let mut asked = Vec::new();
        for _ in 0..requests {
            let Ok(frame) = wire.read() else { break };
            let fields: Vec<&str> = frame.split_whitespace().collect();
            match fields.as_slice() {
                ["ASSETS"] => wire
                    .write(&format!("ASSETS {} {index_hash}", encoded.len()))
                    .unwrap(),
                ["ASSET", name, offset] => {
                    let offset: usize = offset.parse().unwrap();
                    asked.push((name.to_string(), offset as u64));
                    let bytes = if *name == index_hash {
                        &encoded
                    } else {
                        &served[*name]
                    };
                    let end = bytes.len().min(offset + ASSET_CHUNK);
                    wire.write_with_bytes(&format!("DATA {}", end - offset), &bytes[offset..end])
                        .unwrap();
                }
                _ => panic!("unexpected {frame}"),
            }
        }
        asked
    });
    (Files::over(Wire::over(ours).unwrap()).unwrap(), side)
}

#[test]
fn an_index_and_its_files_arrive_and_a_second_fetch_needs_nothing() {
    let root = home("whole");
    let big: Vec<u8> = (0..ASSET_CHUNK * 2 + 5).map(|i| i as u8).collect();
    let small = b"small file".to_vec();
    let index = index_of(&[("big.ztd", &big), ("small.ztd", &small)]);
    let served = BTreeMap::from([(hash(&big), big.clone()), (hash(&small), small.clone())]);
    let (mut files, side) = serve(&index, served, 6);
    let mut cache = AssetCache::new(&root).unwrap();
    let (_, fetched) = fetch_index(&mut files).unwrap().unwrap();
    assert_eq!(fetched, index);
    let mut fetch = AssetFetch::new(&fetched, &mut cache);
    assert_eq!(fetch.progress(), (0, (big.len() + small.len()) as u64));
    fetch.run(&mut cache, &mut files).unwrap();
    assert_eq!(fetch.progress().0, fetch.progress().1);
    drop(files);
    side.join().unwrap();
    // Kept: a new fetch of the same index wants nothing.
    let again = AssetFetch::new(&index, &mut cache);
    assert!(again.finished());
    // Placed for the game under its name, in a folder named by its hash.
    let mount = root.join("mount");
    let placed = cache
        .place(&hash(&small), small.len() as u64, "small.ztd", &mount)
        .unwrap();
    assert_eq!(std::fs::read(&placed).unwrap(), small);
    assert!(placed.parent().unwrap().ends_with(&hash(&small)[..16]));
    assert!(matches!(
        cache.place(&hash(&small), small.len() as u64, "../evil.ztd", &mount),
        Err(CacheError::Rule)
    ));
    // A clip dictionary keeps the game's `@` names; no other kind may have one.
    let clips = cache
        .place(
            &hash(&small),
            small.len() as u64,
            "your@clip@dictionary.zcd",
            &mount,
        )
        .unwrap();
    assert!(clips.ends_with("your@clip@dictionary.zcd"));
    assert!(matches!(
        cache.place(&hash(&small), small.len() as u64, "sign@one.ztd", &mount),
        Err(CacheError::Rule)
    ));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_interrupted_download_resumes_where_it_stopped() {
    let root = home("resume");
    let big: Vec<u8> = (0..ASSET_CHUNK * 3).map(|i| (i * 7) as u8).collect();
    let index = index_of(&[("big.ztd", &big)]);
    let served = BTreeMap::from([(hash(&big), big.clone())]);
    let mut cache = AssetCache::new(&root).unwrap();
    // The first connection carries one piece, then ends.
    let (mut files, side) = serve(&index, served.clone(), 1);
    let mut fetch = AssetFetch::new(&index, &mut cache);
    assert!(!fetch.step(&mut cache, &mut files).unwrap());
    drop(files);
    side.join().unwrap();
    // The second asks from the end of what arrived.
    let (mut files, side) = serve(&index, served, 8);
    let mut fetch = AssetFetch::new(&index, &mut cache);
    // What the player is told counts the part that is here.
    assert_eq!(fetch.missing(), (ASSET_CHUNK as u64 * 2, 1));
    fetch.run(&mut cache, &mut files).unwrap();
    assert_eq!(fetch.received(), ASSET_CHUNK as u64 * 2);
    drop(files);
    let asked = side.join().unwrap();
    assert_eq!(
        asked.first().map(|(_, offset)| *offset),
        Some(ASSET_CHUNK as u64)
    );
    assert!(cache.has(&hash(&big), big.len() as u64));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_file_with_a_wrong_hash_is_not_asked_for_again_beyond_what_was_agreed() {
    let root = home("agreed");
    let (good, real) = (b"a good file".to_vec(), b"the real file".to_vec());
    let index = index_of(&[("a.ztd", &real), ("b.ztd", &good)]);
    let served = BTreeMap::from([
        (hash(&real), b"a forged file".to_vec()),
        (hash(&good), good.clone()),
    ]);
    let (mut files, side) = serve(&index, served, 8);
    let mut cache = AssetCache::new(&root).unwrap();
    let mut fetch = AssetFetch::new(&index, &mut cache);
    let (agreed, _) = fetch.missing();
    assert!(matches!(
        fetch.run(&mut cache, &mut files),
        Err(FetchError::Hashes)
    ));
    assert_eq!(fetch.received(), agreed, "every file once");
    assert!(cache.has(&hash(&good), good.len() as u64));
    drop(files);
    side.join().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn files_that_do_not_match_their_hash_are_refused_and_the_fetch_fails() {
    let root = home("wrong");
    let real = b"the real file".to_vec();
    let index = index_of(&[("a.ztd", &real)]);
    // The server sends other bytes of the same length under the listed hash.
    let served = BTreeMap::from([(hash(&real), b"a forged file".to_vec())]);
    let (mut files, side) = serve(&index, served, 8);
    let mut cache = AssetCache::new(&root).unwrap();
    let mut fetch = AssetFetch::new(&index, &mut cache);
    assert!(matches!(
        fetch.run(&mut cache, &mut files),
        Err(FetchError::Hashes)
    ));
    assert!(!cache.has(&hash(&real), real.len() as u64));
    drop(files);
    side.join().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_server_that_sends_more_than_it_listed_is_cut_off() {
    let root = home("oversize");
    let listed = b"short".to_vec();
    let index = index_of(&[("a.ztd", &listed)]);
    let served = BTreeMap::from([(hash(&listed), b"far longer than listed".to_vec())]);
    let (mut files, side) = serve(&index, served, 8);
    let mut cache = AssetCache::new(&root).unwrap();
    let mut fetch = AssetFetch::new(&index, &mut cache);
    assert!(matches!(
        fetch.run(&mut cache, &mut files),
        Err(FetchError::Session(romevi_session::Error::BadFrame))
    ));
    drop(files);
    side.join().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_tampered_file_is_found_before_the_game_gets_it_and_old_files_go_first() {
    let root = home("tamper");
    let mut cache = AssetCache::new(&root).unwrap();
    let (one, two) = (b"first".to_vec(), b"second".to_vec());
    for bytes in [&one, &two] {
        let name = hash(bytes);
        cache.append(&name, bytes.len() as u64, 0, bytes).unwrap();
        cache.finish(&name, bytes.len() as u64).unwrap();
    }
    // Appending anywhere but the end of the part is refused.
    let third = b"third".to_vec();
    assert!(matches!(
        cache.append(&hash(&third), 5, 2, b"rd"),
        Err(CacheError::Rule)
    ));
    // Another file under the first's name, with the same length: found by its new time.
    let kept = cache.verified(&hash(&one), 5).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&kept, b"FIRST").unwrap();
    assert!(matches!(
        cache.verified(&hash(&one), 5),
        Err(CacheError::Hash)
    ));
    assert!(!kept.exists());
    // Over the limit: the least recently used goes first, never a pinned one.
    let pinned = BTreeSet::from([hash(&two)]);
    assert_eq!(cache.evict(0, &pinned).unwrap(), 0);
    assert!(cache.has(&hash(&two), 6));
    assert_eq!(cache.evict(0, &BTreeSet::new()).unwrap(), 6);
    cache.save().unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[cfg(unix)]
#[test]
fn a_link_in_the_cache_is_never_written_through() {
    let root = home("link");
    let cache = AssetCache::new(&root).unwrap();
    let bytes = b"linked".to_vec();
    let name = hash(&bytes);
    let shard = root.join("assets/blobs").join(&name[..2]);
    std::fs::create_dir_all(&shard).unwrap();
    std::os::unix::fs::symlink("/tmp", shard.join(format!("{name}.part"))).unwrap();
    assert!(matches!(
        cache.append(&name, 6, 0, &bytes),
        Err(CacheError::Link)
    ));
    let _ = cache.save();
    std::fs::remove_dir_all(&root).unwrap();
}
