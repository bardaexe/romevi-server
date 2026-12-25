// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `romevi.dll` meets, for trying a build of it on this PC without a game and without the portal.
//! The DLL has to be built for this PC's own key (`ROMEVI_MOD_KEY`, see `sign.rs`): only such a one
//! takes the address of another feed.
//!
//! ```text
//! stand_in feed <folder> <port> [rate <bytes a second>] [cut <bytes>] [away]
//!     the portal: <folder>\answer.json and <folder>\romevi-mod-windows.zip (`sign package`), or nothing
//!     published while there is none. rate: that slowly; cut: every answer breaks after so many bytes;
//!     away: the package's link leads to another host
//! stand_in runtime <romevi.dll> <seconds>
//!     a program the DLL takes for a game runtime: loads it and goes on for that long
//! ```

use std::error::Error;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

const PACKAGE: &str = "romevi-mod-windows.zip";
/// What a runtime of the family carries (`romevi-abi`, `runtimes/vodka.toml`). It is no real build's.
static MARK: &str = "VODKA-BUILD-ID:0123456789ab-20260101000000;larp-image-";
/// How often a slowed answer goes on, in a second.
const STEPS: u64 = 20;

#[derive(Clone, Copy, Default)]
struct How {
    rate: Option<u64>,
    cut: Option<u64>,
    away: bool,
}

fn how(words: &[&str]) -> Result<How, Box<dyn Error>> {
    match words {
        [] => Ok(How::default()),
        ["rate", rate, rest @ ..] => Ok(How {
            rate: Some(rate.parse()?),
            ..how(rest)?
        }),
        ["cut", cut, rest @ ..] => Ok(How {
            cut: Some(cut.parse()?),
            ..how(rest)?
        }),
        ["away", rest @ ..] => Ok(How {
            away: true,
            ..how(rest)?
        }),
        _ => Err("rate <bytes a second> | cut <bytes> | away".into()),
    }
}

/// The asked path, and the first byte wanted.
fn asked(stream: &TcpStream) -> std::io::Result<(String, u64)> {
    let mut lines = BufReader::new(stream).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    let mut from = 0;
    for line in lines {
        let line = line?;
        if line.is_empty() {
            break;
        }
        if let Some(range) = line.strip_prefix("Range: bytes=") {
            from = range.trim_end_matches('-').parse().unwrap_or(0);
        }
    }
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    println!("{first} from {from}");
    Ok((path, from))
}

fn head(stream: &mut TcpStream, status: &str, more: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\n{more}Connection: close\r\n\r\n"
    )
}

fn answer(mut stream: TcpStream, folder: &Path, how: How) -> std::io::Result<()> {
    let (path, from) = asked(&stream)?;
    let file = match path.as_str() {
        "/api/v1/downloads/mod" => "answer.json",
        "/romevi-mod-windows.zip" if how.away => {
            return head(
                &mut stream,
                "302 Found",
                "Location: http://localhost:9/other.zip\r\nContent-Length: 0\r\n",
            );
        }
        "/romevi-mod-windows.zip" => PACKAGE,
        _ => "",
    };
    let Ok(mut file) = std::fs::File::open(folder.join(file)) else {
        return head(&mut stream, "404 Not Found", "Content-Length: 0\r\n");
    };
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(from))?;
    let length = format!("Content-Length: {}\r\n", size - from);
    if from == 0 {
        head(&mut stream, "200 OK", &length)?;
    } else {
        let range = format!("Content-Range: bytes {from}-{}/{size}\r\n", size - 1);
        head(&mut stream, "206 Partial Content", &(length + &range))?;
    }
    let mut rest = file.take(if path.ends_with(".zip") {
        how.cut.unwrap_or(u64::MAX)
    } else {
        u64::MAX
    });
    let Some(rate) = how.rate else {
        return std::io::copy(&mut rest, &mut stream).map(|_| ());
    };
    while std::io::copy(&mut rest.by_ref().take(rate / STEPS), &mut stream)? > 0 {
        std::thread::sleep(Duration::from_secs(1) / STEPS as u32);
    }
    Ok(())
}

fn feed(folder: &Path, port: u16, how: How) -> Result<(), Box<dyn Error>> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("the stand-in feed: http://127.0.0.1:{port}");
    std::thread::scope(|scope| {
        for stream in listener.incoming().flatten() {
            scope.spawn(move || {
                if let Err(error) = answer(stream, folder, how) {
                    println!("ended early: {error}");
                }
            });
        }
    });
    Ok(())
}

#[cfg(windows)]
fn runtime(dll: &Path, seconds: u64) -> Result<(), Box<dyn Error>> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
    }
    let name: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
    let begun = std::time::Instant::now();
    // SAFETY: a NUL-terminated path; the DLL is the one to try.
    let loaded = unsafe { LoadLibraryW(name.as_ptr()) };
    if loaded.is_null() {
        return Err(std::io::Error::last_os_error().into());
    }
    println!("loaded in {:?}: the game goes on", begun.elapsed());
    std::thread::sleep(Duration::from_secs(seconds));
    println!("the game ends");
    Ok(())
}

#[cfg(not(windows))]
fn runtime(_: &Path, _: u64) -> Result<(), Box<dyn Error>> {
    Err("a game runtime is a program of Windows".into())
}

fn main() -> Result<(), Box<dyn Error>> {
    std::hint::black_box(MARK);
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match words[..] {
        ["feed", folder, port, ref rest @ ..] => feed(Path::new(folder), port.parse()?, how(rest)?),
        ["runtime", dll, seconds] => runtime(Path::new(dll), seconds.parse()?),
        _ => Err("stand_in feed <folder> <port> [...] | stand_in runtime <romevi.dll> <s>".into()),
    }
}
