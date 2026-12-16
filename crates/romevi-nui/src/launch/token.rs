// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Who the host runs as: its AppContainer, the folder rights it is granted, and the restricted
//! token under it.

use std::{
    ffi::c_void,
    os::windows::{ffi::OsStrExt, io::OwnedHandle},
    path::Path,
};
use windows::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, WIN32_ERROR},
    Security::{
        ACCESS_ALLOWED_ACE, ACL, AclSizeInformation,
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
            GetNamedSecurityInfoW, SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW,
            TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
        },
        CreateRestrictedToken, DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE, EqualSid, FreeSid,
        GetAce, GetAclInformation,
        Isolation::{
            CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
            GetAppContainerFolderPath,
        },
        PSECURITY_DESCRIPTOR, PSID, SID_AND_ATTRIBUTES, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY,
    },
    System::{
        Com::CoTaskMemFree,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};
use windows::core::{PCWSTR, PWSTR, w};

use super::*;

/// An ACE's type that allows (`ACCESS_ALLOWED_ACE_TYPE`).
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
/// An ACE's flags for "inherited by files and folders" (`OBJECT_INHERIT_ACE |
/// CONTAINER_INHERIT_ACE`).
const INHERITED_BY_FILES_AND_FOLDERS: u8 = 0x3;
/// The well-known SID of the built-in Administrators group.
const ADMINISTRATORS_SID: &str = "S-1-5-32-544";

/// A SID Windows allocated, freed with the allocator it names.
pub(super) struct Sid(pub(super) PSID, pub(super) fn(PSID));

impl Drop for Sid {
    fn drop(&mut self) {
        (self.1)(self.0);
    }
}

pub(super) fn free_sid(sid: PSID) {
    // SAFETY: a SID from the AppContainer functions, freed once.
    unsafe {
        let _ = FreeSid(sid);
    }
}

pub(super) fn free_local(sid: PSID) {
    // SAFETY: a SID from ConvertStringSidToSidW, freed once.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sid.0)));
    }
}

/// The AppContainer's SID, making its profile the first time.
pub(super) fn container() -> Result<Sid, String> {
    let name = wide(CONTAINER);
    // SAFETY: valid strings; no capabilities in the profile (they are given at start).
    let made = unsafe {
        CreateAppContainerProfile(
            PCWSTR(name.as_ptr()),
            w!("ROME VI pages"),
            w!("The pages (NUI) of ROME VI servers' resources"),
            None,
        )
    };
    match made {
        Ok(sid) => Ok(Sid(sid, free_sid)),
        Err(made) if made.code() == ERROR_ALREADY_EXISTS.to_hresult() => {
            // SAFETY: a valid string.
            unsafe { DeriveAppContainerSidFromAppContainerName(PCWSTR(name.as_ptr())) }
                .map(|sid| Sid(sid, free_sid))
                .map_err(|e| error("the AppContainer", e))
        }
        Err(made) => Err(error("the AppContainer", made)),
    }
}

pub(super) fn sid_string(sid: PSID) -> Result<String, String> {
    let mut text = PWSTR::null();
    // SAFETY: `sid` is valid; the string is freed below.
    unsafe { ConvertSidToStringSidW(sid, &mut text) }.map_err(|e| error("the SID", e))?;
    // SAFETY: a string Windows made, read then freed once.
    unsafe {
        let string = text.to_string().unwrap_or_default();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(string)
    }
}

pub(super) fn sid_from(text: &str) -> Result<Sid, String> {
    let text = wide(text);
    let mut sid = PSID::default();
    // SAFETY: a valid string; the SID is freed by Sid.
    unsafe { ConvertStringSidToSidW(PCWSTR(text.as_ptr()), &mut sid) }
        .map_err(|e| error("a SID", e))?;
    Ok(Sid(sid, free_local))
}

/// Where the AppContainer may write: its own folder, made by Windows with the profile.
pub(super) fn container_folder(sid: PSID) -> Option<std::path::PathBuf> {
    let text = wide(&sid_string(sid).ok()?);
    // SAFETY: a valid SID string; the path is freed once.
    let path = unsafe { GetAppContainerFolderPath(PCWSTR(text.as_ptr())) }.ok()?;
    // SAFETY: a string Windows made, read then freed once.
    let folder = unsafe {
        let folder = path.to_string().ok();
        CoTaskMemFree(Some(path.0 as *const c_void));
        folder
    }?;
    let temp = std::path::PathBuf::from(folder).join("Temp");
    std::fs::create_dir_all(&temp).ok()?;
    Some(temp)
}

/// Read and run, for the AppContainer, on `folder` and what it holds (the host and the
/// libraries and plugins it loads), once.
pub fn grant(folder: &Path, sid: PSID) -> Result<(), String> {
    const READ_AND_RUN: u32 = 0x0012_00A9; // FILE_GENERIC_READ | FILE_GENERIC_EXECUTE
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: a valid path; the descriptor is freed below and `dacl` points into it.
    let read = unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut dacl),
            None,
            &mut descriptor,
        )
    };
    if read != ERROR_SUCCESS {
        return Err(format!(
            "{} cannot be read: error {}",
            folder.display(),
            read.0
        ));
    }
    let free = |descriptor: PSECURITY_DESCRIPTOR| {
        // SAFETY: the descriptor GetNamedSecurityInfoW allocated, freed once.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
    };
    // Granted already (an earlier start): nothing to do.
    if !dacl.is_null() && granted(dacl, sid, READ_AND_RUN) {
        free(descriptor);
        return Ok(());
    }
    let merged = merged_acl(dacl, sid, READ_AND_RUN);
    free(descriptor);
    let updated = merged.map_err(|merged| {
        format!(
            "the access list of {}: error {}",
            folder.display(),
            merged.0
        )
    })?;
    write_acl(folder, &path, updated)
}

/// `dacl` (none: an empty one) with `access` granted to `sid`, inheritably: a new ACL, freed
/// with `LocalFree`.
fn merged_acl(dacl: *mut ACL, sid: PSID, access: u32) -> Result<*mut ACL, WIN32_ERROR> {
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstrName: PWSTR(sid.0.cast()),
            ..Default::default()
        },
    };
    let mut updated: *mut ACL = std::ptr::null_mut();
    // SAFETY: one valid entry and the folder's own DACL; the new ACL is freed below.
    let merged = unsafe {
        SetEntriesInAclW(
            Some(&[entry]),
            (!dacl.is_null()).then_some(dacl as *const ACL),
            &mut updated,
        )
    };
    if merged != ERROR_SUCCESS {
        return Err(merged);
    }
    Ok(updated)
}

/// `updated` written as the DACL of `folder` (at `path`, a wide string), then freed.
fn write_acl(folder: &Path, path: &[u16], updated: *mut ACL) -> Result<(), String> {
    // SAFETY: a valid path and ACL; the ACL is freed once after.
    let written = unsafe {
        let written = SetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(updated),
            None,
        );
        let _ = LocalFree(Some(HLOCAL(updated.cast())));
        written
    };
    if written != ERROR_SUCCESS {
        return Err(format!(
            "{} cannot be opened to the pages' sandbox: error {}",
            folder.display(),
            written.0
        ));
    }
    Ok(())
}

/// Whether `dacl` already allows `sid` `access`, inheritably.
pub(super) fn granted(dacl: *mut ACL, sid: PSID, access: u32) -> bool {
    let mut size = windows::Win32::Security::ACL_SIZE_INFORMATION::default();
    // SAFETY: `dacl` is a valid ACL; the size of the structure is given.
    let known = unsafe {
        GetAclInformation(
            dacl,
            (&raw mut size).cast(),
            std::mem::size_of_val(&size) as u32,
            AclSizeInformation,
        )
    };
    if known.is_err() {
        return false;
    }
    (0..size.AceCount).any(|index| {
        let mut ace: *mut c_void = std::ptr::null_mut();
        // SAFETY: the index is within the count; the ACE lives in the ACL.
        if unsafe { GetAce(dacl, index, &mut ace) }.is_err() || ace.is_null() {
            return false;
        }
        // SAFETY: every ACE starts with its header; an allowing one (type 0) is an
        // ACCESS_ALLOWED_ACE whose SID starts at SidStart.
        unsafe {
            let allowed = &*ace.cast::<ACCESS_ALLOWED_ACE>();
            allowed.Header.AceType == ACCESS_ALLOWED_ACE_TYPE
                && allowed.Header.AceFlags & INHERITED_BY_FILES_AND_FOLDERS
                    == INHERITED_BY_FILES_AND_FOLDERS
                && allowed.Mask & access == access
                && EqualSid(PSID((&raw const allowed.SidStart).cast_mut().cast()), sid).is_ok()
        }
    })
}

/// The game's token without its privileges and with Administrators only to deny.
pub(super) fn restricted_token() -> Result<OwnedHandle, String> {
    let mut token = HANDLE::default();
    // SAFETY: this process's own token, closed by OwnedHandle.
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_ASSIGN_PRIMARY | TOKEN_QUERY,
            &mut token,
        )
    }
    .map_err(|e| error("the game's token", e))?;
    let token = owned(token);
    let administrators = sid_from(ADMINISTRATORS_SID)?;
    let deny = [SID_AND_ATTRIBUTES {
        Sid: administrators.0,
        Attributes: 0,
    }];
    let mut restricted = HANDLE::default();
    // SAFETY: a valid token and SID; the new token is owned below.
    unsafe {
        CreateRestrictedToken(
            handle(&token),
            DISABLE_MAX_PRIVILEGE,
            Some(&deny),
            None,
            None,
            &mut restricted,
        )
    }
    .map_err(|e| error("a restricted token", e))?;
    Ok(owned(restricted))
}
