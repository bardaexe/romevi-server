// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Starting the host: its options, its environment, the attributes it starts with, and the
//! handle the game keeps on it.

use crate::shm::Shared;
use std::{
    ffi::c_void,
    fs::File,
    os::windows::{ffi::OsStrExt, io::OwnedHandle},
    path::Path,
};
use windows::Win32::{
    Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, WAIT_OBJECT_0},
    Security::{SECURITY_CAPABILITIES, SID_AND_ATTRIBUTES},
    System::{
        JobObjects::{AssignProcessToJobObject, TerminateJobObject},
        Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT,
            CreateProcessAsUserW, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess, GetProcessTimes,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
            ResumeThread, STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
            SetPriorityClass, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
    UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
};
use windows::core::{PCWSTR, PWSTR};

use super::*;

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
/// that does everything for the player (the engine's turns, input, pictures) then waits seconds for
/// a processor: with seven threads as the game's raised ones and a compiler on eight cores, moving
/// pages came to a halt. Above normal it runs when it has something to do. That the game does not lose
/// by it is the pace's to see to (`crate::pace`), and the job's processor cap ([`Limits`]) holds it to
/// its share.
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

/// A process of ours started locked down, suspended until [`Locked::resume`].
pub(super) struct Locked {
    pub(super) process: OwnedHandle,
    /// Its first thread, until it is resumed.
    thread: OwnedHandle,
    /// Its job: closing the last handle ends it.
    pub(super) job: OwnedHandle,
    pub(super) isolation: Isolation,
    pub(super) id: u32,
    pub(super) priority: Result<Priority, String>,
}

impl Locked {
    /// Let it run.
    pub(super) fn resume(&self) {
        // SAFETY: the process's first thread, ours, suspended once at its start.
        unsafe { ResumeThread(handle(&self.thread)) };
    }
}

/// The host, running. Dropping it ends it.
pub struct Host {
    pub(super) process: OwnedHandle,
    pub(super) job: OwnedHandle,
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
            let _ =
                windows::Win32::System::Threading::TerminateProcess(handle(&self.process), KILLED);
        }
    }

    /// The memory with handle `memory` handed to the host: the number of its handle there, for
    /// [`ToHost::View`](crate::ipc::ToHost::View) or [`ToHost::Sound`](crate::ipc::ToHost::Sound).
    /// The host closes it when the view or the recording goes; it goes with the host otherwise.
    pub fn hand(&self, memory: HANDLE) -> Result<u64, String> {
        let mut theirs = HANDLE::default();
        // SAFETY: duplicates a handle of this process into the host's, whose process handle is
        // ours (with every access, as made); the host owns the copy.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                memory,
                handle(&self.process),
                &mut theirs,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .map_err(|e| error("memory for the host", e))?;
        Ok(theirs.0 as usize as u64)
    }

    /// The processor time it has used since its start, kernel and user together; `None` when
    /// Windows does not say.
    pub fn processor_time(&self) -> Option<std::time::Duration> {
        /// Windows counts processor time in 100-nanosecond units.
        const NANOSECONDS_PER_UNIT: u64 = 100;
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        // SAFETY: the process handle is ours; the four times are written for the call.
        unsafe {
            GetProcessTimes(
                handle(&self.process),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )
        }
        .ok()?;
        let units = |time: windows::Win32::Foundation::FILETIME| {
            (u64::from(time.dwHighDateTime) << u32::BITS) | u64::from(time.dwLowDateTime)
        };
        Some(std::time::Duration::from_nanos(
            (units(kernel) + units(user)).saturating_mul(NANOSECONDS_PER_UNIT),
        ))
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
pub(super) const GONE: std::time::Duration = std::time::Duration::from_secs(5);

impl Drop for Host {
    /// Ends it, and waits until it has: a host never overlaps the next one (they share the
    /// picture's memory and the sandbox's folder), and its pipes and memory are not let go
    /// while it may still use them.
    fn drop(&mut self) {
        self.kill();
        let _ = self.wait(GONE);
    }
}

/// How the variables of the launcher's private link to the game start: its pipe and the secret it
/// is spoken with, which are no host's to know.
const LAUNCHER_LINK: &str = "ROMEVI_LAUNCHER_";

/// This process's environment, without the launcher's link, and with TEMP and TMP where the host
/// may write.
pub(super) fn environment(temp: Option<&Path>) -> Vec<u16> {
    let mut variables: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os()
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            let replaced = temp.is_some()
                && (name.eq_ignore_ascii_case("TEMP") || name.eq_ignore_ascii_case("TMP"));
            !replaced && !name.to_uppercase().starts_with(LAUNCHER_LINK)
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

/// The well-known SID of the `internetClient` capability: outgoing connections.
const INTERNET_CLIENT_SID: &str = "S-1-15-3-1";
/// A SID's attribute that it counts (`SE_GROUP_ENABLED`).
const SE_GROUP_ENABLED: u32 = 0x4;
/// The exit code a host ended by the game gets.
pub(super) const KILLED: u32 = 1;

pub(super) const HANDLE_LIST: usize = 0x0002_0002;
pub(super) const SECURITY_CAPABILITIES_ATTRIBUTE: usize = 0x0002_0009;
pub(super) const MITIGATION_POLICY: usize = 0x0002_0007;
pub(super) const CHILD_PROCESS_POLICY: usize = 0x0002_000E;
/// No child process: PROCESS_CREATION_CHILD_PROCESS_RESTRICTED.
pub(super) const NO_CHILD: u32 = 0x01;
/// Heap corruption ends it, ASLR bottom-up, no extension points (AppInit DLLs, hooks), no
/// image from the network or written by a low process. Strict handle checks are not named:
/// an AppContainer has them on by default.
pub(super) const MITIGATIONS: u64 = (1 << 12) | (1 << 16) | (1 << 32) | (1 << 52) | (1 << 56);

/// Strict handle checks off (`STRICT_HANDLE_CHECKS_ALWAYS_OFF`), added to [`MITIGATIONS`]
/// when the player chose so ([`Options::strict_handles`] false).
///
/// With them on, any use of a closed handle ends the process (0xc0000008). That catches a
/// handle mix-up before it can touch the wrong object, but the graphics driver the engine draws
/// through uses one at times while it sets up OpenGL (the NVIDIA driver's own thread, waiting
/// on and setting an event it closed: seen in the debugger, and in nearly half the starts when
/// hosts start together), and then the host ends. Off, such a call fails, as it does in every
/// other program, and the page goes on. What else holds the host is unchanged.
pub(super) const STRICT_HANDLES_OFF: u64 = 2 << 24;

/// The attribute list of a start, and what its entries point to (kept alive with it).
pub(super) struct Attributes {
    pub(super) buffer: Vec<u8>,
    pub(super) _handles: Vec<HANDLE>,
    pub(super) _capabilities: Option<Box<SECURITY_CAPABILITIES>>,
    pub(super) _no_child: Box<u32>,
    pub(super) _mitigations: Box<u64>,
}

impl Attributes {
    pub(super) fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_mut_ptr().cast())
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: initialised in `attributes`, deleted once.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

pub(super) fn attributes(
    handles: Vec<HANDLE>,
    capabilities: Option<SECURITY_CAPABILITIES>,
    locked: bool,
    mitigations: u64,
) -> Result<Attributes, String> {
    // The handle list, the capabilities, and the child and mitigation policies.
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

/// Start `program` (romevi-nui.exe) locked down, handing it the picture's memory.
pub fn start(program: &Path, picture: &Shared, options: &Options) -> Result<Host, String> {
    let (to_host, host_input) = pipe(true)?;
    let (from_host, host_output) = pipe(false)?;
    let frame = frame_handle(picture)?;
    let arguments = format!(
        "{} --frame {}",
        control_arguments(&host_input, &host_output),
        number(&frame)
    );
    let handles = vec![handle(&host_input), handle(&host_output), handle(&frame)];
    let locked = start_locked(program, &PAGES, &arguments, handles, options)?;
    locked.resume();
    drop((host_input, host_output, frame));
    Ok(Host {
        process: locked.process,
        job: locked.job,
        to_host: File::from(to_host),
        from_host: File::from(from_host),
        isolation: locked.isolation,
        id: locked.id,
        priority: locked.priority,
    })
}

/// `program` started in `container` with `arguments` (and the picture's size), locked down as
/// [`super`] says, with `handles` and no other handle of this process. It waits, suspended.
pub(super) fn start_locked(
    program: &Path,
    container: &Container,
    arguments: &str,
    handles: Vec<HANDLE>,
    options: &Options,
) -> Result<Locked, String> {
    let folder = program
        .parent()
        .ok_or_else(|| format!("{} is not in a folder", program.display()))?;
    let wine = under_wine();
    let command = format!(
        "\"{}\" {arguments} --width {} --height {}",
        program.display(),
        options.width,
        options.height
    );
    let Sandbox {
        sid,
        internet,
        token,
        temp,
    } = sandbox(folder, container, options, wine)?;
    let capability = internet.as_ref().map(|internet| SID_AND_ATTRIBUTES {
        Sid: internet.0,
        Attributes: SE_GROUP_ENABLED,
    });
    let capabilities = sid.as_ref().map(|sid| SECURITY_CAPABILITIES {
        AppContainerSid: sid.0,
        Capabilities: capability
            .as_ref()
            .map_or(std::ptr::null_mut(), |c| std::ptr::from_ref(c).cast_mut()),
        CapabilityCount: u32::from(capability.is_some()),
        Reserved: 0,
    });
    let launch = Launch {
        program,
        handles,
        capabilities,
        mitigations: if options.strict_handles {
            MITIGATIONS
        } else {
            MITIGATIONS | STRICT_HANDLES_OFF
        },
        token,
        environment: environment(temp.as_deref()),
        directory: folder.as_os_str().encode_wide().chain([0]).collect(),
    };
    let mut command: Vec<u16> = wide(&command);

    let process = launch.create_held(wine, &mut command)?;
    let (process_handle, thread) = (owned(process.hProcess), owned(process.hThread));
    let job = into_job(&process_handle, options, wine)?;
    let priority = raise_priority(&process_handle, options);
    Ok(Locked {
        process: process_handle,
        thread,
        job,
        isolation: if wine {
            Isolation::Wine
        } else {
            Isolation::Container
        },
        id: process.dwProcessId,
        priority,
    })
}

/// The picture's memory, as a handle only the host inherits.
pub(super) fn frame_handle(picture: &Shared) -> Result<OwnedHandle, String> {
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
    Ok(owned(frame))
}

/// A handle as the host is told of it: its number.
pub(super) fn number(owned: &OwnedHandle) -> usize {
    handle(owned).0 as usize
}

/// The host's two control pipes on its command line.
pub(super) fn control_arguments(host_input: &OwnedHandle, host_output: &OwnedHandle) -> String {
    format!(
        "--control-in {} --control-out {}",
        number(host_input),
        number(host_output)
    )
}

/// What the host runs as; all `None` under Wine.
struct Sandbox {
    /// Its AppContainer, granted the host's folder.
    sid: Option<Sid>,
    /// The internet capability, when the pages may reach the web.
    internet: Option<Sid>,
    /// The restricted token.
    token: Option<OwnedHandle>,
    /// The folder it may write.
    temp: Option<std::path::PathBuf>,
}

/// What the host runs as, out of Wine.
fn sandbox(
    folder: &Path,
    of: &Container,
    options: &Options,
    wine: bool,
) -> Result<Sandbox, String> {
    let (sid, internet, token, temp) = if wine {
        (None, None, None, None)
    } else {
        let sid = container(of)?;
        grant(folder, sid.0)?;
        let internet = if options.network {
            Some(sid_from(INTERNET_CLIENT_SID)?)
        } else {
            None
        };
        let temp = container_folder(sid.0);
        (Some(sid), internet, Some(restricted_token()?), temp)
    };
    Ok(Sandbox {
        sid,
        internet,
        token,
        temp,
    })
}

/// What every try at starting the host is given.
struct Launch<'a> {
    program: &'a Path,
    handles: Vec<HANDLE>,
    capabilities: Option<SECURITY_CAPABILITIES>,
    mitigations: u64,
    token: Option<OwnedHandle>,
    environment: Vec<u16>,
    directory: Vec<u16>,
}

impl Launch<'_> {
    /// The host started suspended, with the policies where Windows has them.
    fn create_held(
        &self,
        wine: bool,
        command: &mut Vec<u16>,
    ) -> Result<PROCESS_INFORMATION, String> {
        // A Windows without one of the mitigations refuses them all: start without them then.
        match self.create(!wine, command) {
            Err(_) if !wine => self.create(false, command),
            started => started,
        }
    }

    /// The host started suspended, `locked` with the child and mitigation policies.
    fn create(&self, locked: bool, command: &mut Vec<u16>) -> Result<PROCESS_INFORMATION, String> {
        let mut attributes = attributes(
            self.handles.clone(),
            self.capabilities,
            locked,
            self.mitigations,
        )?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attributes.list();
        // No standard handles. Without this, a start that inherits handles gives the host the
        // numbers of the game's own (whatever the game was started with), which the handle
        // list does not hand down: numbers that name nothing in the host, or later one of its
        // own handles.
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
        // The engine makes a window that is visible for a moment as it starts. Shown like this it is
        // not activated, and the game stays in front.
        startup.StartupInfo.wShowWindow = SW_SHOWNOACTIVATE.0 as u16;
        // No console at all (not a hidden one: that would be a child process, conhost).
        let flags = EXTENDED_STARTUPINFO_PRESENT
            | CREATE_SUSPENDED
            | DETACHED_PROCESS
            | CREATE_UNICODE_ENVIRONMENT;
        let mut process = PROCESS_INFORMATION::default();
        // SAFETY: every pointer is valid for the call; the command line is writable.
        let started = unsafe {
            match &self.token {
                Some(token) => CreateProcessAsUserW(
                    Some(handle(token)),
                    PCWSTR::null(),
                    Some(PWSTR(command.as_mut_ptr())),
                    None,
                    None,
                    true,
                    flags,
                    Some(self.environment.as_ptr().cast()),
                    PCWSTR(self.directory.as_ptr()),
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
                    Some(self.environment.as_ptr().cast()),
                    PCWSTR(self.directory.as_ptr()),
                    &startup.StartupInfo,
                    &mut process,
                ),
            }
        };
        drop(attributes);
        started
            .map(|()| process)
            .map_err(|e| error(&format!("{} did not start", self.program.display()), e))
    }
}

/// The suspended host put in its job; it is ended when that fails (out of Wine).
fn into_job(
    process_handle: &OwnedHandle,
    options: &Options,
    wine: bool,
) -> Result<OwnedHandle, String> {
    let job = match job(&options.limits, wine) {
        Ok(job) => job,
        Err(e) => {
            // SAFETY: the suspended process is ours.
            let _ = unsafe {
                windows::Win32::System::Threading::TerminateProcess(handle(process_handle), KILLED)
            };
            return Err(e);
        }
    };
    // SAFETY: both handles are ours.
    let assigned = unsafe { AssignProcessToJobObject(handle(&job), handle(process_handle)) };
    if let Err(e) = assigned
        && !wine
    {
        // SAFETY: the suspended process is ours.
        let _ = unsafe {
            windows::Win32::System::Threading::TerminateProcess(handle(process_handle), KILLED)
        };
        return Err(error("the job", e));
    }
    Ok(job)
}

/// The host's priority class, set before its first instruction: the engine's threads inherit
/// the class as they start.
fn raise_priority(process_handle: &OwnedHandle, options: &Options) -> Result<Priority, String> {
    match options.priority {
        Priority::Normal => Ok(Priority::Normal),
        Priority::AboveNormal => {
            // SAFETY: the suspended process is ours, with every access.
            let set =
                unsafe { SetPriorityClass(handle(process_handle), ABOVE_NORMAL_PRIORITY_CLASS) };
            set.map(|()| Priority::AboveNormal)
                .map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_host_is_given_the_launcher_s_link() {
        // SAFETY: names of this test's own, which nothing else in this process reads.
        unsafe {
            std::env::set_var("ROMEVI_LAUNCHER_TEST_SECRET", "kept");
            std::env::set_var("ROMEVI_NUI_TEST_SETTING", "given");
        }
        let temp = Path::new("C:\\host-temp");
        let block = String::from_utf16_lossy(&environment(Some(temp)));
        assert!(!block.to_uppercase().contains(LAUNCHER_LINK));
        assert!(block.contains("ROMEVI_NUI_TEST_SETTING=given\0"));
        assert!(block.contains("TEMP=C:\\host-temp\0") && block.contains("TMP=C:\\host-temp\0"));
        assert!(block.ends_with("\0\0"));
    }
}
