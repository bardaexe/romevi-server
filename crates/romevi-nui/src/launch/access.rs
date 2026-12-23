// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who may open what is made with a name: the player's own user and nobody else.
//!
//! An AppContainer runs as the player's user too, but Windows lets it open only what names the
//! container (or all of them) in its access list. This list names neither, so the pages' host
//! cannot open the overlay's links even if it knew their names. The label keeps processes of a
//! lower integrity out as well.

use windows::Win32::{
    Foundation::{HANDLE, HLOCAL, LocalFree},
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
        TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};
use windows::core::PCWSTR;

use super::*;

/// The access list of the player alone, for what is made with a name.
pub(super) struct UserOnly(PSECURITY_DESCRIPTOR);

impl UserOnly {
    pub(super) fn new() -> Result<Self, String> {
        let user = user_sid()?;
        // All of it to the user, inherited from nowhere (P); not to be read, written or run by a
        // process of a lower integrity than medium.
        let list = wide(&format!("D:P(A;;GA;;;{user})S:(ML;;NRNWNX;;;ME)"));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a valid string; the descriptor is freed once, in `drop`.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(list.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|e| error("the links' access list", e))?;
        Ok(Self(descriptor))
    }

    /// As Windows takes it; `inherited`: the handle made goes to a process started with it in its
    /// handle list. Valid while `self` lives.
    pub(super) fn attributes(&self, inherited: bool) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: inherited.into(),
        }
    }
}

impl Drop for UserOnly {
    fn drop(&mut self) {
        // SAFETY: the descriptor Windows allocated in `new`, freed once.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.0.0)));
        }
    }
}

/// The SID of the user this process runs as, as text.
fn user_sid() -> Result<String, String> {
    let mut token = HANDLE::default();
    // SAFETY: this process's own token, closed by its owner below.
    unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }
        .map_err(|e| error("this process's token", e))?;
    let token = owned(token);
    let mut size = 0u32;
    // SAFETY: asks for the size only (fails with "insufficient buffer" by design).
    let _ = unsafe { GetTokenInformation(handle(&token), TokenUser, None, 0, &mut size) };
    // Eight-byte words: the structure starts with a pointer.
    let mut buffer = vec![0u64; (size as usize).div_ceil(std::mem::size_of::<u64>())];
    // SAFETY: a buffer of the size asked for, aligned for the structure it receives; the SID it
    // points to lies in the same buffer, alive through the call.
    unsafe {
        GetTokenInformation(
            handle(&token),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut size,
        )
        .map_err(|e| error("this process's user", e))?;
        sid_string((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}
