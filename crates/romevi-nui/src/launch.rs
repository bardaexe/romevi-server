// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting the host locked down. What a page runs was written by a server, and servers are not
//! trusted: the host is a process that can reach almost nothing of the player's PC.
//!
//! - An **AppContainer** (`ROMEVI.Pages`): no file of the player's, no device (camera,
//!   microphone), no other program's windows or named objects, and no network unless a page
//!   lists sites ([`Options::network`]: then the `internetClient` capability, the internet
//!   and nothing on this PC or its network). It reads the folder it runs from, which this
//!   grants it, and writes only its own folder (`%LOCALAPPDATA%\Packages\romevi.pages`).
//! - A **restricted token** under it: no privileges, and the Administrators group only to deny.
//! - A **job**: one process (no child), memory and processor capped ([`Limits`]), no
//!   clipboard, no desktop or display changes, no other process's windows; it ends with
//!   the game (the job closes with the game's handle to it).
//! - **Above-normal priority** ([`Priority`]): a window-less background process at normal
//!   priority gets next to no processor time beside a game that fills every core, and the
//!   pages then lag or stop. The job's processor cap still holds it to its share.
//! - **Mitigations**: no extension points (no DLL that Windows would inject), no DLL from the
//!   network or written by a low process, heap corruption ends the process. Strict handle
//!   checks stay on as the AppContainer gives them, unless the player turned them off
//!   ([`Options::strict_handles`], `STRICT_HANDLES_OFF` says why one would).
//!
//! Its only links to the game are two pipes and the picture's memory, handed to it at start
//! and nothing else (the handle list): no socket, no name another program could open.
//!
//! Under Wine or Proton none of that is enforced: Wine runs every program as the Linux user
//! with all of its rights, and has no AppContainer, token or job limits to speak of. There the
//! host runs as a plain process; what the engine itself refuses ([`crate::web`]: other sites,
//! files, devices, popups, the clipboard) is all that holds. [`Host::isolation`] says which.
use crate::shm::Shared;
use std::{
    ffi::c_void,
    fs::File,
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle, RawHandle},
    },
    path::Path,
};
use windows::Win32::{
    Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE,
        HANDLE_FLAG_INHERIT, HLOCAL, LocalFree, SetHandleInformation, WAIT_OBJECT_0,
    },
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
        PSECURITY_DESCRIPTOR, PSID, SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES,
        SUB_CONTAINERS_AND_OBJECTS_INHERIT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY,
    },
    System::{
        Com::CoTaskMemFree,
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
            JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
            JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP,
            JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
            JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
            JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
            JOB_OBJECT_UILIMIT_WRITECLIPBOARD, JOBOBJECT_BASIC_UI_RESTRICTIONS,
            JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JobObjectBasicUIRestrictions, JobObjectCpuRateControlInformation,
            JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
        },
        LibraryLoader::{GetModuleHandleW, GetProcAddress},
        Pipes::CreatePipe,
        Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
            CreateProcessAsUserW, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcessToken,
            PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW,
            SetPriorityClass, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
};
use windows::core::{PCWSTR, PWSTR, s, w};

/// The AppContainer every copy of ROME VI on the PC runs pages in.
pub const CONTAINER: &str = "ROMEVI.Pages";

/// What the host may use.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most memory it may commit, in bytes.
    pub memory: usize,
    /// The share of the processors it may use: 1.0 is one processor's worth.
    pub processors: f32,
}

impl Default for Limits {
    /// 2 GiB, and two processors' worth (or a quarter of the PC, if that is more).
    ///
    /// The processor cap stays with the host's raised [`Priority`]: the priority decides who
    /// runs first when both want a processor, the cap how much the host may take in all, so a
    /// page that spins its script still cannot take more than its share from the game.
    fn default() -> Self {
        let count = std::thread::available_parallelism().map_or(4, |count| count.get());
        Self {
            memory: 2 << 30,
            processors: (count as f32 / 4.0).max(2.0),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The pages list sites on the web: the host may reach the internet (only the sites
    /// listed, which the engine holds it to).
    pub network: bool,
    pub width: u32,
    pub height: u32,
    pub limits: Limits,
    /// Keep strict handle checks (the AppContainer's default): any use of a closed handle ends
    /// the host. `false` turns them off (`STRICT_HANDLES_OFF`), for graphics drivers that use
    /// one while they set up. The player's choice (`ROMEVI_PAGES_STRICT_HANDLES`, which the
    /// framework reads).
    pub strict_handles: bool,
    /// The host's priority class. The game uses [`Priority::AboveNormal`]; `Normal` is for
    /// measuring what the raise is worth (`drive --priority normal`).
    pub priority: Priority,
}

/// The priority class the host runs in.
///
/// The host is a background process without a window, beside a game in front that fills every
/// core (and raises some of its own threads above normal). At normal priority its one thread
/// that does everything for the player (the engine's turns, input, pictures, "alive") then
/// waits seconds for a processor: pages lag, and the game takes the silence for a hang. Above
/// normal it runs when it has something to do; the job's processor cap ([`Limits`]) still
/// holds it to its share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    Normal,
    AboveNormal,
}

impl Priority {
    /// As the log says it.
    pub fn name(self) -> &'static str {
        match self {
            Priority::Normal => "normal",
            Priority::AboveNormal => "above normal",
        }
    }
}

/// How the host is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Isolation {
    /// AppContainer, restricted token, job and mitigations (Windows).
    Container,
    /// A plain process with what the job gives: Wine and Proton enforce none of the rest.
    Wine,
}

/// The host, running. Dropping it ends it.
pub struct Host {
    process: OwnedHandle,
    job: OwnedHandle,
    /// The game's words to it.
    pub to_host: File,
    /// Its words to the game.
    pub from_host: File,
    pub isolation: Isolation,
    pub id: u32,
    /// The priority class it runs in, or why the one asked for could not be set (it then runs
    /// at normal priority, which is not a reason not to run).
    pub priority: Result<Priority, String>,
}

impl Host {
    /// End it now (and anything it may have started).
    pub fn kill(&self) {
        // SAFETY: the job and process handles are ours. The process too: under Wine it may not
        // be in the job.
        unsafe {
            let _ = TerminateJobObject(handle(&self.job), 1);
            let _ = windows::Win32::System::Threading::TerminateProcess(handle(&self.process), 1);
        }
    }

    /// Its exit code once it has ended.
    pub fn ended(&self) -> Option<u32> {
        self.wait(std::time::Duration::ZERO)
    }

    /// Wait up to `timeout` for it to end: its exit code if it did.
    pub fn wait(&self, timeout: std::time::Duration) -> Option<u32> {
        let process = handle(&self.process);
        let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the process handle is ours; the wait is bounded.
        if unsafe { WaitForSingleObject(process, milliseconds) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: as above.
        unsafe { GetExitCodeProcess(process, &mut code) }.ok()?;
        Some(code)
    }
}

/// How long dropping a host waits for it to be gone.
const GONE: std::time::Duration = std::time::Duration::from_secs(5);

impl Drop for Host {
    /// Ends it, and waits until it has: a host never overlaps the next one (they share the
    /// picture's memory and the sandbox's folder), and its pipes and memory are not let go
    /// while it may still use them.
    fn drop(&mut self) {
        self.kill();
        let _ = self.wait(GONE);
    }
}

fn handle(owned: &OwnedHandle) -> HANDLE {
    use std::os::windows::io::AsRawHandle;
    HANDLE(owned.as_raw_handle())
}

fn owned(raw: HANDLE) -> OwnedHandle {
    // SAFETY: `raw` is a handle this process just opened and gives up here.
    unsafe { OwnedHandle::from_raw_handle(raw.0 as RawHandle) }
}

fn error(what: &str, error: impl std::fmt::Display) -> String {
    format!("{what}: {error}")
}

/// Wine (and Proton, which is Wine) says so in its ntdll.
pub fn under_wine() -> bool {
    // SAFETY: looks a name up in a module every process has.
    unsafe {
        GetModuleHandleW(w!("ntdll.dll"))
            .is_ok_and(|ntdll| GetProcAddress(ntdll, s!("wine_get_version")).is_some())
    }
}

/// A SID Windows allocated, freed with the allocator it names.
struct Sid(PSID, fn(PSID));

impl Drop for Sid {
    fn drop(&mut self) {
        (self.1)(self.0);
    }
}

fn free_sid(sid: PSID) {
    // SAFETY: a SID from the AppContainer functions, freed once.
    unsafe {
        let _ = FreeSid(sid);
    }
}

fn free_local(sid: PSID) {
    // SAFETY: a SID from ConvertStringSidToSidW, freed once.
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sid.0)));
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The AppContainer's SID, making its profile the first time.
fn container() -> Result<Sid, String> {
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

fn sid_string(sid: PSID) -> Result<String, String> {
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

fn sid_from(text: &str) -> Result<Sid, String> {
    let text = wide(text);
    let mut sid = PSID::default();
    // SAFETY: a valid string; the SID is freed by Sid.
    unsafe { ConvertStringSidToSidW(PCWSTR(text.as_ptr()), &mut sid) }
        .map_err(|e| error("a SID", e))?;
    Ok(Sid(sid, free_local))
}

/// Where the AppContainer may write: its own folder, made by Windows with the profile.
fn container_folder(sid: PSID) -> Option<std::path::PathBuf> {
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
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: READ_AND_RUN,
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
    free(descriptor);
    if merged != ERROR_SUCCESS {
        return Err(format!(
            "the access list of {}: error {}",
            folder.display(),
            merged.0
        ));
    }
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
fn granted(dacl: *mut ACL, sid: PSID, access: u32) -> bool {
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
            allowed.Header.AceType == 0
                && allowed.Header.AceFlags & 0x3 == 0x3
                && allowed.Mask & access == access
                && EqualSid(PSID((&raw const allowed.SidStart).cast_mut().cast()), sid).is_ok()
        }
    })
}

/// A pipe whose one end the host inherits: (the game's end, the host's end). The game's end is
/// never inheritable, not even for a moment (another start in the game, one that hands down
/// every inheritable handle, could take it); the host's is, until the host is started and it
/// is closed here.
fn pipe(host_reads: bool) -> Result<(OwnedHandle, OwnedHandle), String> {
    let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
    // SAFETY: out pointers to two handles, owned below; neither is inheritable.
    unsafe { CreatePipe(&mut read, &mut write, None, 1 << 20) }.map_err(|e| error("a pipe", e))?;
    let (read, write) = (owned(read), owned(write));
    let (game, host) = if host_reads {
        (write, read)
    } else {
        (read, write)
    };
    // SAFETY: the host's end is ours; the host inherits it (and only it, the handle list).
    unsafe { SetHandleInformation(handle(&host), HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|e| error("a pipe", e))?;
    Ok((game, host))
}

/// The game's environment, with TEMP and TMP where the host may write.
fn environment(temp: Option<&Path>) -> Vec<u16> {
    let mut variables: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            temp.is_none()
                || !(name.eq_ignore_ascii_case("TEMP") || name.eq_ignore_ascii_case("TMP"))
        })
        .collect();
    if let Some(temp) = temp {
        for name in ["TEMP", "TMP"] {
            variables.push((name.into(), temp.as_os_str().to_owned()));
        }
    }
    variables.sort_by_key(|(name, _)| name.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (name, value) in variables {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

const HANDLE_LIST: usize = 0x0002_0002;
const SECURITY_CAPABILITIES_ATTRIBUTE: usize = 0x0002_0009;
const MITIGATION_POLICY: usize = 0x0002_0007;
const CHILD_PROCESS_POLICY: usize = 0x0002_000E;
/// No child process: PROCESS_CREATION_CHILD_PROCESS_RESTRICTED.
const NO_CHILD: u32 = 0x01;
/// Heap corruption ends it, ASLR bottom-up, no extension points (AppInit DLLs, hooks), no
/// image from the network or written by a low process. Strict handle checks are not named:
/// an AppContainer has them on by default.
const MITIGATIONS: u64 = (1 << 12) | (1 << 16) | (1 << 32) | (1 << 52) | (1 << 56);

/// Strict handle checks off (`STRICT_HANDLE_CHECKS_ALWAYS_OFF`), added to [`MITIGATIONS`]
/// when the player chose so ([`Options::strict_handles`] false).
///
/// With them on, any use of a closed handle ends the process (0xc0000008). That catches a
/// handle mix-up before it can touch the wrong object, but the graphics driver the engine draws
/// through uses one at times while it sets up OpenGL (the NVIDIA driver's own thread, waiting
/// on and setting an event it closed: seen in the debugger, and in nearly half the starts when
/// hosts start together), and then the host ends. Off, such a call fails, as it does in every
/// other program, and the page goes on. What else holds the host is unchanged.
const STRICT_HANDLES_OFF: u64 = 2 << 24;

/// The attribute list of a start, and what its entries point to (kept alive with it).
struct Attributes {
    buffer: Vec<u8>,
    _handles: Vec<HANDLE>,
    _capabilities: Option<Box<SECURITY_CAPABILITIES>>,
    _no_child: Box<u32>,
    _mitigations: Box<u64>,
}

impl Attributes {
    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_mut_ptr().cast())
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: initialised in `attributes`, deleted once.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

fn attributes(
    handles: Vec<HANDLE>,
    capabilities: Option<SECURITY_CAPABILITIES>,
    locked: bool,
    mitigations: u64,
) -> Result<Attributes, String> {
    let count = 1 + u32::from(capabilities.is_some()) + if locked { 2 } else { 0 };
    let mut size = 0usize;
    // SAFETY: asks for the size only (fails with "insufficient buffer" by design).
    let _ = unsafe { InitializeProcThreadAttributeList(None, count, None, &mut size) };
    let mut attributes = Attributes {
        buffer: vec![0u8; size],
        _handles: handles,
        _capabilities: capabilities.map(Box::new),
        _no_child: Box::new(NO_CHILD),
        _mitigations: Box::new(mitigations),
    };
    let list = attributes.list();
    // SAFETY: a buffer of the size asked for.
    unsafe { InitializeProcThreadAttributeList(Some(list), count, None, &mut size) }
        .map_err(|e| error("the start's attributes", e))?;
    let update = |attribute: usize, value: *const c_void, size: usize| {
        // SAFETY: `value` points to `size` bytes kept alive by `attributes`.
        unsafe { UpdateProcThreadAttribute(list, 0, attribute, Some(value), size, None, None) }
            .map_err(|e| error("the start's attributes", e))
    };
    update(
        HANDLE_LIST,
        attributes._handles.as_ptr().cast(),
        attributes._handles.len() * std::mem::size_of::<HANDLE>(),
    )?;
    if let Some(capabilities) = &attributes._capabilities {
        update(
            SECURITY_CAPABILITIES_ATTRIBUTE,
            (&raw const **capabilities).cast(),
            std::mem::size_of::<SECURITY_CAPABILITIES>(),
        )?;
    }
    if locked {
        update(
            CHILD_PROCESS_POLICY,
            (&raw const *attributes._no_child).cast(),
            std::mem::size_of::<u32>(),
        )?;
        update(
            MITIGATION_POLICY,
            (&raw const *attributes._mitigations).cast(),
            std::mem::size_of::<u64>(),
        )?;
    }
    Ok(attributes)
}

/// The game's token without its privileges and with Administrators only to deny.
fn restricted_token() -> Result<OwnedHandle, String> {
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
    let administrators = sid_from("S-1-5-32-544")?;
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

/// The job the host runs in. Under Wine what it cannot hold is left out.
fn job(limits: &Limits, wine: bool) -> Result<OwnedHandle, String> {
    // SAFETY: an anonymous job, owned below.
    let job =
        owned(unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(|e| error("a job", e))?);
    let mut extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    extended.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    extended.BasicLimitInformation.ActiveProcessLimit = 1;
    extended.ProcessMemoryLimit = limits.memory;
    let set = |class, value: *const c_void, size: usize| {
        // SAFETY: `value` points to a structure of `size` bytes of the class.
        unsafe { SetInformationJobObject(handle(&job), class, value, size as u32) }
    };
    let held = set(
        JobObjectExtendedLimitInformation,
        (&raw const extended).cast(),
        std::mem::size_of_val(&extended),
    );
    if let Err(e) = held
        && !wine
    {
        return Err(error("the job's limits", e));
    }
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
            | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
            | JOB_OBJECT_UILIMIT_EXITWINDOWS
            | JOB_OBJECT_UILIMIT_GLOBALATOMS
            | JOB_OBJECT_UILIMIT_HANDLES
            | JOB_OBJECT_UILIMIT_READCLIPBOARD
            | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
            | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS,
    };
    let held = set(
        JobObjectBasicUIRestrictions,
        (&raw const ui).cast(),
        std::mem::size_of_val(&ui),
    );
    if let Err(e) = held
        && !wine
    {
        return Err(error("the job's window limits", e));
    }
    let count = std::thread::available_parallelism().map_or(4, |count| count.get()) as f32;
    let rate = ((limits.processors / count).min(1.0) * 10_000.0).max(100.0) as u32;
    let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
        ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
        ..Default::default()
    };
    cpu.Anonymous.CpuRate = rate;
    let held = set(
        JobObjectCpuRateControlInformation,
        (&raw const cpu).cast(),
        std::mem::size_of_val(&cpu),
    );
    if let Err(e) = held
        && !wine
        && rate < 10_000
    {
        return Err(error("the job's processor limit", e));
    }
    Ok(job)
}

/// Start `program` (romevi-nui.exe) locked down, handing it the picture's memory.
pub fn start(program: &Path, picture: &Shared, options: &Options) -> Result<Host, String> {
    let folder = program
        .parent()
        .ok_or_else(|| format!("{} is not in a folder", program.display()))?;
    let wine = under_wine();
    let (to_host, host_input) = pipe(true)?;
    let (from_host, host_output) = pipe(false)?;
    // The picture's memory, as a handle only the host inherits.
    let mut frame = HANDLE::default();
    // SAFETY: duplicates a handle of this process into this process, owned below.
    unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            picture.handle(),
            GetCurrentProcess(),
            &mut frame,
            0,
            true,
            DUPLICATE_SAME_ACCESS,
        )
    }
    .map_err(|e| error("the picture's memory", e))?;
    let frame = owned(frame);
    let number = |owned: &OwnedHandle| (handle(owned).0 as usize).to_string();
    let command = format!(
        "\"{}\" --control-in {} --control-out {} --frame {} --width {} --height {}",
        program.display(),
        number(&host_input),
        number(&host_output),
        number(&frame),
        options.width,
        options.height
    );
    let handles = vec![handle(&host_input), handle(&host_output), handle(&frame)];

    let (sid, internet, token, temp) = if wine {
        (None, None, None, None)
    } else {
        let sid = container()?;
        grant(folder, sid.0)?;
        let internet = if options.network {
            Some(sid_from("S-1-15-3-1")?)
        } else {
            None
        };
        let temp = container_folder(sid.0);
        (Some(sid), internet, Some(restricted_token()?), temp)
    };
    let capability = internet.as_ref().map(|internet| SID_AND_ATTRIBUTES {
        Sid: internet.0,
        Attributes: 0x4, // SE_GROUP_ENABLED
    });
    let capabilities = sid.as_ref().map(|sid| SECURITY_CAPABILITIES {
        AppContainerSid: sid.0,
        Capabilities: capability
            .as_ref()
            .map_or(std::ptr::null_mut(), |c| std::ptr::from_ref(c).cast_mut()),
        CapabilityCount: u32::from(capability.is_some()),
        Reserved: 0,
    });
    let environment = environment(temp.as_deref());
    let directory: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut command: Vec<u16> = wide(&command);
    let mitigations = if options.strict_handles {
        MITIGATIONS
    } else {
        MITIGATIONS | STRICT_HANDLES_OFF
    };

    let launch = |locked: bool, command: &mut Vec<u16>| -> Result<PROCESS_INFORMATION, String> {
        let mut attributes = attributes(handles.clone(), capabilities, locked, mitigations)?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes.list();
        // No standard handles. Without this, a start that inherits handles gives the host the
        // numbers of the game's own (whatever the game was started with), which the handle
        // list does not hand down: numbers that name nothing in the host, or later one of its
        // own handles.
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        // No console at all (not a hidden one: that would be a child process, conhost).
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | CREATE_SUSPENDED
            | DETACHED_PROCESS
            | CREATE_UNICODE_ENVIRONMENT;
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: every pointer is valid for the call; the command line is writable.
        let started = unsafe {
            match &token {
                Some(token) => CreateProcessAsUserW(
                    Some(handle(token)),
                    PCWSTR::null(),
                    Some(PWSTR(command.as_mut_ptr())),
                    None,
                    None,
                    true,
                    flags,
                    Some(environment.as_ptr().cast()),
                    PCWSTR(directory.as_ptr()),
                    &startup.StartupInfo,
                    &mut process,
                ),
                None => CreateProcessW(
                    PCWSTR::null(),
                    Some(PWSTR(command.as_mut_ptr())),
                    None,
                    None,
                    true,
                    flags,
                    Some(environment.as_ptr().cast()),
                    PCWSTR(directory.as_ptr()),
                    &startup.StartupInfo,
                    &mut process,
                ),
            }
        };
        drop(attributes);
        started
            .map(|()| process)
            .map_err(|e| error(&format!("{} did not start", program.display()), e))
    };
    // A Windows without one of the mitigations refuses them all: start without them then.
    let process = match launch(!wine, &mut command) {
        Ok(process) => process,
        Err(_) if !wine => launch(false, &mut command)?,
        Err(e) => return Err(e),
    };
    let (process_handle, thread) = (owned(process.hProcess), owned(process.hThread));
    let job = match job(&options.limits, wine) {
        Ok(job) => job,
        Err(e) => {
            // SAFETY: the suspended process is ours.
            let _ = unsafe {
                windows::Win32::System::Threading::TerminateProcess(handle(&process_handle), 1)
            };
            return Err(e);
        }
    };
    // SAFETY: both handles are ours.
    let assigned = unsafe { AssignProcessToJobObject(handle(&job), handle(&process_handle)) };
    if let Err(e) = assigned
        && !wine
    {
        // SAFETY: the suspended process is ours.
        let _ = unsafe {
            windows::Win32::System::Threading::TerminateProcess(handle(&process_handle), 1)
        };
        return Err(error("the job", e));
    }
    // Before its first instruction: the engine's threads inherit the class as they start.
    let priority = match options.priority {
        Priority::Normal => Ok(Priority::Normal),
        Priority::AboveNormal => {
            // SAFETY: the suspended process is ours, with every access.
            let set =
                unsafe { SetPriorityClass(handle(&process_handle), ABOVE_NORMAL_PRIORITY_CLASS) };
            set.map(|()| Priority::AboveNormal)
                .map_err(|e| e.to_string())
        }
    };
    // SAFETY: the process's first thread, ours, started once.
    unsafe { ResumeThread(handle(&thread)) };
    drop((host_input, host_output, frame, thread));
    Ok(Host {
        process: process_handle,
        job,
        to_host: File::from(to_host),
        from_host: File::from(from_host),
        isolation: if wine {
            Isolation::Wine
        } else {
            Isolation::Container
        },
        id: process.dwProcessId,
        priority,
    })
}
