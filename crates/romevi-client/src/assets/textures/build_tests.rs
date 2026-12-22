// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use super::*;
use romevi_session::assets::dds::{DDS_MAGIC, HEADER_LEN, format_of};

/// The DXGI numbers of BC1 and BC7.
const BC1: u32 = 71;
const BC7: u32 = 98;

/// A `.dds` file (DX10 header) of these sizes, its levels filled with their own numbers.
pub(super) fn dds_file(width: u32, height: u32, dxgi: u32, levels: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; HEADER_LEN + 20];
    let mut put = |at: usize, value: u32| bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    put(0, DDS_MAGIC);
    put(4, 124);
    put(12, height);
    put(16, width);
    put(28, levels);
    put(84, u32::from_le_bytes(*b"DX10"));
    put(HEADER_LEN, dxgi);
    put(HEADER_LEN + 4, 3);
    put(HEADER_LEN + 12, 1);
    let format = format_of(dxgi).unwrap();
    for level in 0..levels {
        let size = dds::level_bytes(width, height, format, level) as usize;
        bytes.extend((0..size).map(|at| (at as u8) ^ (level as u8 * 37)));
    }
    bytes
}

#[test]
fn a_texture_is_tiled_into_its_class_whole() {
    let (class, bytes) = tiled(&dds_file(256, 256, BC7, 7)).unwrap();
    // 256 x 256 BC7 with its chain to 4 x 4 is a Pair: 64, 16 and 4 KiB for the three largest
    // levels and one 4 KiB block for the four smallest, 22 pages.
    assert_eq!(class >> 32 & 0x7, 1);
    assert_eq!(bytes.len(), 22 * 4096);
    assert!(bytes.iter().any(|&byte| byte != 0));
}

#[test]
fn a_damaged_file_is_not_tiled() {
    let mut bytes = dds_file(64, 64, BC1, 1);
    bytes.pop();
    assert!(tiled(&bytes).is_err());
    assert!(tiled(b"not a texture").is_err());
}

#[test]
fn a_store_and_a_table_are_written_once_under_names_of_their_contents() {
    let folder = std::env::temp_dir().join(format!("romevi-textures-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("a.dds");
    fs::write(&file, dds_file(64, 64, BC1, 1)).unwrap();
    let source = |hash: &str, host: &Path| Source {
        hash: hash.to_owned(),
        host: host.to_path_buf(),
    };
    let hash = "a".repeat(64);
    let missing = folder.join("missing.dds");
    let sources = [source(&hash, &file), source(&"b".repeat(64), &missing)];
    let written = store(&folder, &sources).unwrap().unwrap();
    // The missing file is left out; the name is the same for the same contents.
    assert_eq!(written.keys, [content_key(&hash)]);
    assert!(written.file.ends_with(".ttpf") && !written.file.contains('_'));
    let again = store(&folder, &sources).unwrap().unwrap();
    assert_eq!(again.file, written.file);
    let on_disk = fs::read(folder.join(&written.file)).unwrap();
    assert_eq!(&on_disk[..4], b"ETPF");
    assert_eq!(on_disk.len() % 65536, 0);
    assert_eq!(store(&folder, &[source(&hash, &missing)]).unwrap(), None);
    let table = alias_table(&folder, &[(2, 20), (1, 10)]).unwrap();
    assert!(table.ends_with(".tdup"));
    assert_eq!(&fs::read(folder.join(table)).unwrap()[..4], b"EDUP");
    let _ = fs::remove_dir_all(&folder);
}

#[test]
fn a_content_key_is_the_key_of_its_hash_name() {
    assert_eq!(content_key("ab"), romevi_natives::model_key("romevi:ab"));
}
