//! Read-only release downloads on the existing public game TCP endpoint.
//! Only release manifests/installers/runtime archives are addressable.
use crate::Server;
use std::{
    io::{self, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
pub(super) struct Paths {
    launcher: PathBuf,
    game: PathBuf,
    active: AtomicUsize,
}
impl Paths {
    fn new(launcher: &Path, game: &Path) -> io::Result<Self> {
        let launcher = launcher.canonicalize()?;
        let game = game.canonicalize()?;
        if !launcher.is_dir() || !game.is_dir() {
            return Err(io::Error::other("download paths must be directories"));
        }
        Ok(Self {
            launcher,
            game,
            active: AtomicUsize::new(0),
        })
    }
    fn path(&self, uri: &str) -> Option<PathBuf> {
        let (root, name) = if let Some(name) = uri.strip_prefix("/Launcher/") {
            (&self.launcher, name)
        } else if let Some(name) = uri.strip_prefix("/GameFile/") {
            (&self.game, name)
        } else {
            return None;
        };
        if name.len() > 120
            || name.contains("..")
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        {
            return None;
        }
        let allowed = name == "latest.json"
            || (uri.starts_with("/GameFile/") && name == "release-notes.txt")
            || (uri.starts_with("/Launcher/")
                && name.starts_with("romevi-launcher-")
                && name.ends_with("-Setup.exe"))
            || (uri.starts_with("/GameFile/")
                && name.starts_with("romevi-cnd-win64-")
                && name.ends_with(".zip"));
        if !allowed {
            return None;
        }
        let file = root.join(name).canonicalize().ok()?;
        (file.starts_with(root) && file.is_file()).then_some(file)
    }
    pub(super) fn answer(&self, mut socket: TcpStream, line: &str) -> io::Result<()> {
        socket.set_write_timeout(Some(Duration::from_secs(15)))?;
        let fields = line.split_whitespace().collect::<Vec<_>>();
        let [method, uri, version] = fields.as_slice() else {
            return status(&mut socket, "400 Bad Request");
        };
        if !matches!(*version, "HTTP/1.0" | "HTTP/1.1") || !matches!(*method, "GET" | "HEAD") {
            return status(&mut socket, "405 Method Not Allowed");
        }
        let Some(file) = self.path(uri) else {
            return status(&mut socket, "404 Not Found");
        };
        let mut file = std::fs::File::open(file)?;
        let length = file.metadata()?.len();
        if length > 512 * 1024 * 1024 {
            return status(&mut socket, "413 Content Too Large");
        }
        let previous = self.active.fetch_add(1, Ordering::AcqRel);
        let _slot = Slot(&self.active);
        if previous >= 4 {
            return status(&mut socket, "503 Service Unavailable");
        }
        let mime = if uri.ends_with(".json") {
            "application/json"
        } else if uri.ends_with(".txt") {
            "text/plain; charset=utf-8"
        } else {
            "application/octet-stream"
        };
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {length}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n"
        )?;
        if *method == "GET" {
            io::copy(&mut file, &mut socket)?;
        }
        Ok(())
    }
}
struct Slot<'a>(&'a AtomicUsize);
impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
pub(super) fn status(socket: &mut TcpStream, status: &str) -> io::Result<()> {
    write!(
        socket,
        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}
impl Server {
    pub fn set_downloads(&self, launcher: &Path, game: &Path) -> io::Result<()> {
        self.shared
            .downloads
            .set(Paths::new(launcher, game)?)
            .map_err(|_| io::Error::other("download paths already configured"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn downloads_allow_only_release_paths() {
        let root =
            std::env::temp_dir().join(format!("romevi-download-paths-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in [
            "latest.json",
            "secret.pem",
            "romevi-launcher-1.0.0-Setup.exe",
            "romevi-cnd-win64-1.0.0.zip",
        ] {
            std::fs::write(root.join(name), b"fixture").unwrap();
        }
        let paths = Paths::new(&root, &root).unwrap();
        assert!(paths.path("/Launcher/latest.json").is_some());
        assert!(paths.path("/GameFile/romevi-cnd-win64-1.0.0.zip").is_some());
        for uri in [
            "/Launcher/secret.pem",
            "/Launcher/../secret.pem",
            "/GameFile/%2e%2e/secret.pem",
            "/GameFile/romevi-launcher-1.0.0-Setup.exe",
            "/home/romevi/latest.json",
        ] {
            assert!(paths.path(uri).is_none());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
