// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What can go wrong between the host and the runtime module.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Library(#[from] libloading::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("runtime DLL ABI mismatch or invalid reply")]
    Abi,
    #[error("runtime command failed: {0}")]
    Runtime(String),
    #[error("resource files must be UTF-8")]
    Encoding,
}
