// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! The portal over HTTPS, through Windows' own WinHTTP: its certificates and its proxy settings, no
//! cookies, no sign-in, nothing told of the player. `winhttp.dll` is taken from Windows' folder by its
//! full path and only when something is to be downloaded, so one that lies beside the game is not used.
//!
//! Only [`allowed`] places are asked, after a redirect too: Windows follows none by itself.

use std::ffi::{CStr, c_void};
use std::io::Read;

use crate::address::{Address, allowed};
use crate::feed::{Source, Why};
use crate::{manifest, os, os_updater};

/// The portal's API.
const PORTAL: &str = "https://api.romevi.net";
/// Names another feed, for a `romevi.dll` built with this PC's own key. A released one has no such key,
/// and this name is not in it.
const PORTAL_VARIABLE: &str = "ROMEVI_MOD_FEED";
const NEWEST: &str = "/api/v1/downloads/mod";
/// The largest answer read, in bytes. The manifest names some hundred files.
const ANSWER_MAX: u64 = 8 * 1024 * 1024;
const REDIRECTS: usize = 3;
const AGENT: &str = concat!("romevi-mod/", env!("CARGO_PKG_VERSION"));

const OK: u32 = 200;
const PARTIAL: u32 = 206;
const REDIRECTED: std::ops::Range<u32> = 300..400;
const NOT_FOUND: u32 = 404;

/// Milliseconds for finding the host, connecting, sending and each wait for more.
const TIMEOUTS: [i32; 4] = [15_000, 15_000, 30_000, 30_000];
/// WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: the player's own proxy settings.
const PROXY_OF_WINDOWS: u32 = 4;
/// WINHTTP_FLAG_SECURE.
const SECURE: u32 = 0x0080_0000;
/// WINHTTP_OPTION_REDIRECT_POLICY, and its value for "never".
const REDIRECT_POLICY: u32 = 88;
const NEVER: u32 = 0;
/// WINHTTP_QUERY_STATUS_CODE, _LOCATION and _CONTENT_RANGE.
const STATUS_CODE: u32 = 19;
const LOCATION: u32 = 33;
const CONTENT_RANGE: u32 = 53;
/// Room for a header's text, in UTF-16 units: a signed link is long.
const HEADER_MAX: usize = 8192;

type Handle = *mut c_void;
type Text = *const u16;

/// WinHTTP's functions used here.
struct WinHttp {
    open: unsafe extern "system" fn(Text, u32, Text, Text, u32) -> Handle,
    set_timeouts: unsafe extern "system" fn(Handle, i32, i32, i32, i32) -> i32,
    connect: unsafe extern "system" fn(Handle, Text, u16, u32) -> Handle,
    open_request:
        unsafe extern "system" fn(Handle, Text, Text, Text, Text, *const Text, u32) -> Handle,
    set_option: unsafe extern "system" fn(Handle, u32, *const c_void, u32) -> i32,
    send: unsafe extern "system" fn(Handle, Text, u32, *const c_void, u32, u32, usize) -> i32,
    receive: unsafe extern "system" fn(Handle, *mut c_void) -> i32,
    query: unsafe extern "system" fn(Handle, u32, Text, *mut c_void, *mut u32, *mut u32) -> i32,
    read: unsafe extern "system" fn(Handle, *mut c_void, u32, *mut u32) -> i32,
    close: unsafe extern "system" fn(Handle) -> i32,
}

impl WinHttp {
    fn load() -> Option<Self> {
        let dll = os::Dll::load(&os_updater::windows_folder()?.join("winhttp.dll")).ok()?;
        // SAFETY: WinHTTP's documented functions of these names, with the signatures above.
        unsafe {
            Some(Self {
                open: function(&dll, c"WinHttpOpen")?,
                set_timeouts: function(&dll, c"WinHttpSetTimeouts")?,
                connect: function(&dll, c"WinHttpConnect")?,
                open_request: function(&dll, c"WinHttpOpenRequest")?,
                set_option: function(&dll, c"WinHttpSetOption")?,
                send: function(&dll, c"WinHttpSendRequest")?,
                receive: function(&dll, c"WinHttpReceiveResponse")?,
                query: function(&dll, c"WinHttpQueryHeaders")?,
                read: function(&dll, c"WinHttpReadData")?,
                close: function(&dll, c"WinHttpCloseHandle")?,
            })
        }
    }
}

/// The DLL's function `name` as an `F`.
///
/// # Safety
/// `F` is a pointer to a function of that one's signature.
unsafe fn function<F: Copy>(dll: &os::Dll, name: &CStr) -> Option<F> {
    const { assert!(size_of::<F>() == size_of::<Handle>()) };
    let at = dll.export(name)?;
    // SAFETY: the caller's promise; both are one pointer.
    Some(unsafe { std::mem::transmute_copy(&at) })
}

/// One of WinHTTP's handles, closed when it is dropped.
struct Open<'a>(&'a WinHttp, Handle);

impl<'a> Open<'a> {
    fn new(windows: &'a WinHttp, handle: Handle) -> Result<Self, Why> {
        if handle.is_null() {
            return Err(failed());
        }
        Ok(Self(windows, handle))
    }
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        // SAFETY: an open handle of ours, closed once.
        unsafe { (self.0.close)(self.1) };
    }
}

/// What Windows' last error means here.
fn failed() -> Why {
    /// ERROR_WINHTTP_TIMEOUT, _NAME_NOT_RESOLVED, _CANNOT_CONNECT, _CONNECTION_ERROR and
    /// _SECURE_FAILURE.
    const KNOWN: [(i32, &str); 5] = [
        (12002, "it does not answer"),
        (12007, "its name is not found"),
        (12029, "no connection"),
        (12030, "the connection broke"),
        (12175, "no secure connection: look at this PC's clock"),
    ];
    let code = std::io::Error::last_os_error().raw_os_error();
    let code = code.unwrap_or_default();
    let known = KNOWN.iter().find(|(known, _)| *known == code);
    Why::Offline(known.map_or_else(|| format!("error {code}"), |(_, words)| (*words).to_owned()))
}

/// The portal, or the feed a local build was told.
fn portal() -> Option<Address> {
    let named = manifest::LOCAL_KEY.and_then(|_| std::env::var(PORTAL_VARIABLE).ok());
    Address::parse(named.as_deref().unwrap_or(PORTAL))
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The portal's feed.
pub struct Portal {
    windows: WinHttp,
    portal: Address,
}

impl Portal {
    pub fn new() -> Option<Self> {
        Some(Self {
            windows: WinHttp::load()?,
            portal: portal()?,
        })
    }

    /// Ask `address`, from its byte `from` on; redirects are followed to allowed places alone.
    fn get(&self, mut address: Address, from: u64) -> Result<Answer<'_>, Why> {
        for _ in 0..=REDIRECTS {
            if !allowed(&address, &self.portal) {
                return Err(Why::Elsewhere);
            }
            let answer = self.ask(&address, from)?;
            if !REDIRECTED.contains(&answer.status) {
                return Ok(answer);
            }
            let to = answer.header(LOCATION).and_then(|to| address.join(&to));
            address = to.ok_or(Why::Refused(answer.status))?;
        }
        Err(Why::Elsewhere)
    }

    fn ask(&self, address: &Address, from: u64) -> Result<Answer<'_>, Why> {
        let windows = &self.windows;
        let none = std::ptr::null();
        let [find, connect, send, receive] = TIMEOUTS;
        let (agent, host) = (wide(AGENT), wide(&address.host));
        let (verb, path) = (wide("GET"), wide(&address.path));
        let range = wide(&format!("Range: bytes={from}-\r\n"));
        let (headers, length) = match from {
            0 => (none, 0),
            _ => (range.as_ptr(), range.len() as u32 - 1),
        };
        let secure = if address.secure { SECURE } else { 0 };
        let never = NEVER;
        // SAFETY: WinHTTP's functions with NUL-terminated texts, an option of the size said, and handles
        // that are open; all live through each call.
        unsafe {
            let session = (windows.open)(agent.as_ptr(), PROXY_OF_WINDOWS, none, none, 0);
            let session = Open::new(windows, session)?;
            (windows.set_timeouts)(session.1, find, connect, send, receive);
            let connection = (windows.connect)(session.1, host.as_ptr(), address.port, 0);
            let connection = Open::new(windows, connection)?;
            let request = (windows.open_request)(
                connection.1,
                verb.as_ptr(),
                path.as_ptr(),
                none,
                none,
                std::ptr::null(),
                secure,
            );
            let request = Open::new(windows, request)?;
            let policy = (&raw const never).cast();
            if (windows.set_option)(request.1, REDIRECT_POLICY, policy, size_of::<u32>() as u32)
                == 0
                || (windows.send)(request.1, headers, length, std::ptr::null(), 0, 0, 0) == 0
                || (windows.receive)(request.1, std::ptr::null_mut()) == 0
            {
                return Err(failed());
            }
            let mut answer = Answer {
                request,
                _connection: connection,
                _session: session,
                status: 0,
            };
            let status = answer.header(STATUS_CODE);
            answer.status = status
                .and_then(|text| text.parse().ok())
                .ok_or(Why::Answer)?;
            Ok(answer)
        }
    }
}

impl Source for Portal {
    fn newest(&self) -> Result<Option<Vec<u8>>, Why> {
        let address = self.portal.join(NEWEST).ok_or(Why::Answer)?;
        let answer = self.get(address, 0)?;
        match answer.status {
            OK => {
                let mut bytes = Vec::new();
                let read = answer.take(ANSWER_MAX).read_to_end(&mut bytes);
                read.map_err(|_| Why::Lost)?;
                Ok(Some(bytes))
            }
            NOT_FOUND => Ok(None),
            status => Err(Why::Refused(status)),
        }
    }

    fn package(&self, url: &str, from: u64) -> Result<(u64, Box<dyn Read + '_>), Why> {
        let address = self.portal.join(url).ok_or(Why::Elsewhere)?;
        let answer = self.get(address, from)?;
        let at = match answer.status {
            OK => 0,
            PARTIAL => answer
                .header(CONTENT_RANGE)
                .and_then(|range| begins_at(&range))
                .ok_or(Why::Answer)?,
            status => return Err(Why::Refused(status)),
        };
        Ok((at, Box::new(answer)))
    }
}

/// The first byte a `Content-Range` names: `bytes 100-199/200`.
fn begins_at(range: &str) -> Option<u64> {
    let (first, _) = range.strip_prefix("bytes ")?.split_once('-')?;
    first.parse().ok()
}

/// An answer, its body still to be read. The request is closed before what it belongs to.
struct Answer<'a> {
    request: Open<'a>,
    _connection: Open<'a>,
    _session: Open<'a>,
    status: u32,
}

impl Answer<'_> {
    fn header(&self, which: u32) -> Option<String> {
        let mut text = vec![0u16; HEADER_MAX];
        let mut bytes = size_of_val(text.as_slice()) as u32;
        let (name, index) = (std::ptr::null(), std::ptr::null_mut());
        let to = text.as_mut_ptr().cast();
        // SAFETY: an open request whose answer has come, and a buffer of the size said.
        let told =
            unsafe { (self.request.0.query)(self.request.1, which, name, to, &mut bytes, index) };
        (told != 0).then(|| String::from_utf16_lossy(&text[..bytes as usize / size_of::<u16>()]))
    }
}

impl Read for Answer<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut read = 0;
        let most = u32::try_from(out.len()).unwrap_or(u32::MAX);
        let to = out.as_mut_ptr().cast();
        // SAFETY: an open request, and a buffer of at least the size said.
        let went = unsafe { (self.request.0.read)(self.request.1, to, most, &mut read) };
        if went == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(read as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partial_answer_says_where_it_begins() {
        assert_eq!(begins_at("bytes 100-199/200"), Some(100));
        assert_eq!(begins_at("bytes */200"), None);
    }

    #[test]
    fn a_released_dll_knows_no_other_feed() {
        assert!(PORTAL.starts_with("https://"));
        if manifest::LOCAL_KEY.is_none() {
            assert_eq!(portal(), Address::parse(PORTAL));
        }
    }
}
