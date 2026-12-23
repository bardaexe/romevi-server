// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The hard ceilings of streamed assets, enforced by the server and by every game. A server's
//! owner may allow less (`assets_max_*` in server.toml), never more.

/// Bytes in a mebibyte.
pub const MIB: u64 = 1024 * 1024;
/// Bytes in a gibibyte.
pub const GIB: u64 = 1024 * MIB;

/// The largest single asset file.
pub const MAX_ASSET_FILE: u64 = 2 * GIB;
/// The most one resource's assets may weigh together.
pub const MAX_ASSET_RESOURCE: u64 = 8 * GIB;
/// The most every running resource's assets may weigh together.
pub const MAX_ASSET_TOTAL: u64 = 32 * GIB;
/// The most asset files a server streams, all resources together.
pub const MAX_ASSET_FILES: usize = 16_384;
/// The largest asset index (the JSON list of every streamed file).
pub const MAX_ASSET_INDEX: usize = 4 * 1024 * 1024;
/// How many bytes of an asset one `ASSET` request answers with (the pages' chunk).
pub const ASSET_CHUNK: usize = crate::nui::BLOB_CHUNK;
/// The longest asset file name (its leaf, with the extension), in bytes.
pub const MAX_ASSET_NAME: usize = 80;
/// The longest asset path inside its resource, in bytes.
pub const MAX_ASSET_PATH: usize = 180;
/// The most folders an asset path may go down inside its resource's `stream/` folder.
pub const MAX_ASSET_DEPTH: usize = 8;
/// The longest path the game's loose-file streamer takes: `fiDeviceLocal::FixName` copies into a
/// 256-byte buffer (RVA `0x011348F0`), less room for its own prefix and terminator.
pub const MAX_MOUNT_PATH: usize = 250;
/// The longest game name a data file stands in for (`as`), in bytes.
pub const MAX_AS: usize = 128;
/// The most data files (`data_files`) one resource lists.
pub const MAX_DATA_FILES: usize = 64;
/// The most files one resource's `replace` lists.
pub const MAX_REPLACE: usize = 1024;
/// The largest text data file (`.meta`, `.xml`) the game is given.
pub const MAX_TEXT_DATA: u64 = 4 * MIB;
