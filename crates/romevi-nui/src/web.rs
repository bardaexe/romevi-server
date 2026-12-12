//! The web server the pages load from: this machine only, one address per resource (so each
//! page is an origin of its own, its files at the root as on FiveM), files from the player's
//! cache. It also takes the pages' callbacks and holds each until the server answers.
use romevi_session::resource::{ui, ui_cache::Page};
use serde_json::Value;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};

const BRIDGE: &str = include_str!("../assets/bridge.js");
const ROOT: &str = include_str!("../assets/root.html");
/// jQuery, which FiveM gives every page at `nui://game/ui/jquery.js` (MIT licence, see the file).
const JQUERY: &str = include_str!("../assets/jquery.js");
/// The largest callback body: what one packet to the server carries, less its wrapping.
const MAX_BODY: usize = romevi_session::packet::MAX_PACKET - 1024;
/// How long a page waits for the server's answer to a callback.
const CALLBACK_TIMEOUT: Duration = Duration::from_secs(30);

/// A page called its resource.
#[derive(Debug, PartialEq)]
pub struct Callback {
    pub resource: String,
    pub name: String,
    pub id: u64,
    pub body: Value,
}

type Pending = Arc<Mutex<HashMap<u64, mpsc::SyncSender<(u16, Value)>>>>;

/// What every site shares: the secret the pages prove themselves with, and the callbacks
/// that wait for the server.
pub struct Web {
    token: String,
    pending: Pending,
    next: AtomicU64,
    callbacks: Mutex<mpsc::Sender<Callback>>,
}

/// One address being served; dropping it stops it.
pub struct Site {
    pub port: u16,
    stop: Arc<AtomicBool>,
}

impl Site {
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{}", self.port, encode_path(path))
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)),
            Duration::from_millis(200),
        );
    }
}

enum Content {
    Root,
    Page(Page),
}

struct Request {
    method: String,
    target: String,
    host: String,
    token: Option<String>,
    body: Vec<u8>,
}

impl Web {
    /// `callbacks` gets every callback a page makes.
    pub fn new(callbacks: mpsc::Sender<Callback>) -> std::io::Result<Arc<Self>> {
        let mut secret = [0u8; 16];
        getrandom::fill(&mut secret).map_err(|error| std::io::Error::other(error.to_string()))?;
        Ok(Arc::new(Self {
            token: hex::encode(secret),
            pending: Arc::default(),
            next: AtomicU64::new(1),
            callbacks: Mutex::new(callbacks),
        }))
    }

    /// The page that holds every resource's page in a frame.
    pub fn serve_root(self: &Arc<Self>) -> std::io::Result<Site> {
        self.serve(Content::Root)
    }

    /// A resource's page and its files.
    pub fn serve_page(self: &Arc<Self>, page: Page) -> std::io::Result<Site> {
        self.serve(Content::Page(page))
    }

    /// The server answered callback `id`.
    pub fn reply(&self, id: u64, status: u16, body: Value) {
        let waiting = self.pending.lock().ok().and_then(|mut p| p.remove(&id));
        if let Some(waiting) = waiting {
            let _ = waiting.try_send((status, body));
        }
    }

    fn serve(self: &Arc<Self>, content: Content) -> std::io::Result<Site> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let (web, content, stopped) = (Arc::clone(self), Arc::new(content), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("romevi-nui-web".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopped.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let (web, content) = (Arc::clone(&web), Arc::clone(&content));
                    let _ = std::thread::Builder::new()
                        .name("romevi-nui-request".into())
                        .spawn(move || {
                            let _ = web.connection(stream, &content, port);
                        });
                }
            })?;
        Ok(Site { port, stop })
    }

    fn connection(&self, stream: TcpStream, content: &Content, port: u16) -> std::io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_nodelay(true)?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut stream = stream;
        // One request after another on the connection, until the page closes it.
        loop {
            let request = match read_request(&mut reader) {
                Ok(Some(request)) => request,
                Ok(None) => return Ok(()),
                Err(_) => return respond(&mut stream, 400, "text/plain", b"bad request"),
            };
            // Only a page that was given this address may ask: a web page elsewhere that
            // points a name at 127.0.0.1 (DNS rebinding) sends its own name as Host.
            if request.host != format!("127.0.0.1:{port}") {
                respond(&mut stream, 403, "text/plain", b"forbidden")?;
                continue;
            }
            let (status, mime, body) = self.answer(&request, content);
            respond(&mut stream, status, &mime, &body)?;
        }
    }

    fn answer(&self, request: &Request, content: &Content) -> (u16, String, Vec<u8>) {
        let plain =
            |status: u16, text: &str| (status, "text/plain".to_owned(), text.as_bytes().to_vec());
        let path = request.target.split(['?', '#']).next().unwrap_or_default();
        let Some(path) = decode_path(path) else {
            return plain(400, "bad path");
        };
        let path = path.trim_start_matches('/');
        match (request.method.as_str(), content) {
            ("GET" | "HEAD", Content::Root) if path.is_empty() => (
                200,
                "text/html; charset=utf-8".into(),
                ROOT.as_bytes().to_vec(),
            ),
            ("GET" | "HEAD", Content::Page(_)) if path == "__nui/jquery.js" => {
                (200, "text/javascript".into(), JQUERY.as_bytes().to_vec())
            }
            ("GET" | "HEAD", Content::Page(page)) => match page.read(path) {
                Some(bytes) => {
                    let mime = ui::mime(path);
                    if mime == "text/html" {
                        (
                            200,
                            "text/html; charset=utf-8".into(),
                            self.prepare(&page.resource, &bytes),
                        )
                    } else {
                        (200, mime.to_owned(), bytes)
                    }
                }
                None => plain(404, "not a file of this page"),
            },
            ("POST", Content::Page(page)) => {
                let Some(name) = path.strip_prefix("__nui/callback/") else {
                    return plain(404, "not a callback");
                };
                if request.token.as_deref() != Some(self.token.as_str()) {
                    return plain(403, "forbidden");
                }
                let (status, body) = self.callback(&page.resource, name, &request.body);
                (
                    status,
                    "application/json".into(),
                    serde_json::to_vec(&body).unwrap_or_else(|_| b"null".to_vec()),
                )
            }
            _ => plain(405, "method not allowed"),
        }
    }

    /// A page's HTML as the engine gets it: the bridge first, and FiveM's jQuery address.
    fn prepare(&self, resource: &str, html: &[u8]) -> Vec<u8> {
        let html =
            String::from_utf8_lossy(html).replace("nui://game/ui/jquery.js", "/__nui/jquery.js");
        let quote = |text: &str| serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        let bridge = format!(
            "<script>{}</script>",
            BRIDGE
                .replace("__RESOURCE__", &quote(resource))
                .replace("__TOKEN__", &quote(&self.token))
        );
        // After <head> when there is one, so the page's own scripts find the bridge in place.
        let lower = html.to_ascii_lowercase();
        let at = lower
            .find("<head")
            .and_then(|head| lower[head..].find('>').map(|end| head + end + 1))
            .or_else(|| {
                lower
                    .find("<html")
                    .and_then(|tag| lower[tag..].find('>').map(|end| tag + end + 1))
            })
            .unwrap_or(0);
        let at = if lower.is_char_boundary(at) && lower.len() == html.len() {
            at
        } else {
            0
        };
        format!("{}{bridge}{}", &html[..at], &html[at..]).into_bytes()
    }

    fn callback(&self, resource: &str, name: &str, body: &[u8]) -> (u16, Value) {
        // FiveM pages send JSON whatever content type they claim; anything else is a string.
        let body = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(body).into_owned()))
        };
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (send, receive) = mpsc::sync_channel(1);
        if let Ok(mut pending) = self.pending.lock() {
            pending.insert(id, send);
        }
        let sent = self.callbacks.lock().is_ok_and(|callbacks| {
            callbacks
                .send(Callback {
                    resource: resource.to_owned(),
                    name: name.to_owned(),
                    id,
                    body,
                })
                .is_ok()
        });
        let answer = if sent {
            receive.recv_timeout(CALLBACK_TIMEOUT).ok()
        } else {
            None
        };
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&id);
        }
        answer.unwrap_or((
            504,
            serde_json::json!({"error": "the server did not answer"}),
        ))
    }
}

fn read_request(reader: &mut BufReader<TcpStream>) -> std::io::Result<Option<Request>> {
    let bad = || std::io::Error::other("bad request");
    let mut line = String::new();
    if reader.by_ref().take(16 * 1024).read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().ok_or_else(bad)?, parts.next().ok_or_else(bad)?);
    let mut request = Request {
        method: method.to_owned(),
        target: target.to_owned(),
        host: String::new(),
        token: None,
        body: Vec::new(),
    };
    let mut length = 0usize;
    for _ in 0..128 {
        let mut header = String::new();
        if reader.by_ref().take(16 * 1024).read_line(&mut header)? == 0 {
            return Err(bad());
        }
        let header = header.trim_end();
        if header.is_empty() {
            if length > MAX_BODY {
                return Err(bad());
            }
            request.body = vec![0; length];
            reader.read_exact(&mut request.body)?;
            return Ok(Some(request));
        }
        let (name, value) = header.split_once(':').ok_or_else(bad)?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => request.host = value.to_owned(),
            "content-length" => length = value.parse().map_err(|_| bad())?,
            "x-nui-token" => request.token = Some(value.to_owned()),
            "transfer-encoding" => return Err(bad()),
            _ => {}
        }
    }
    Err(bad())
}

fn respond(stream: &mut TcpStream, status: u16, mime: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        504 => "Gateway Timeout",
        _ => "Status",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

/// `%20` and the like, as the page wrote them, back to the file's name. `None`: not a path.
fn decode_path(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = path.get(index + 1..index + 3)?;
            output.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok()
}

fn encode_path(path: &str) -> String {
    let mut output = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'-' | b'_' | b'~') {
            output.push(char::from(byte));
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use romevi_session::resource::{hash, ui::UiIndex};
    use std::collections::BTreeMap;

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn page(name: &str) -> (Folder, Page) {
        let root =
            std::env::temp_dir().join(format!("romevi-nui-web-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let files: BTreeMap<String, Vec<u8>> = [
            (
                "ui/index.html",
                &b"<!doctype html><html><head><title>x</title><script src=\"nui://game/ui/jquery.js\"></script></head><body></body></html>"[..],
            ),
            ("ui/My Font.woff2", &[0u8, 1, 2, 255][..]),
        ]
        .into_iter()
        .map(|(path, bytes)| (path.to_owned(), bytes.to_vec()))
        .collect();
        for bytes in files.values() {
            std::fs::write(root.join(hash(bytes)), bytes).unwrap();
        }
        let index = UiIndex::build("ui/index.html", &files).unwrap();
        let page = Page::open(&root, "hud", "v1", index);
        (Folder(root), page)
    }

    /// One request, as a page's engine would make it: the status, and the body.
    fn request(port: u16, head: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .write_all(format!("{head}\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes())
            .unwrap();
        stream.write_all(body).unwrap();
        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        let status = status.split_whitespace().nth(1).unwrap().parse().unwrap();
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header.trim_end().is_empty() {
                break;
            }
            if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        (status, body)
    }

    #[test]
    fn a_page_is_served_from_the_cache_with_the_bridge_and_only_to_its_own_address() {
        let (sender, _callbacks) = mpsc::channel();
        let web = Web::new(sender).unwrap();
        let (_folder, page) = page("files");
        let site = web.serve_page(page).unwrap();
        let host = format!("Host: 127.0.0.1:{}", site.port);
        let (status, body) = request(
            site.port,
            &format!("GET /ui/index.html?x=1 HTTP/1.1\r\n{host}"),
            b"",
        );
        let html = String::from_utf8(body).unwrap();
        assert_eq!(status, 200);
        // The bridge is first in <head>, with the resource's name; jQuery is ours.
        let head = html.find("<head>").unwrap();
        assert!(html[head..].starts_with("<head><script>"));
        assert!(html.contains("var resource = \"hud\"") && html.contains(&web.token));
        assert!(html.contains("src=\"/__nui/jquery.js\"") && !html.contains("nui://game"));
        let (status, body) = request(
            site.port,
            &format!("GET /ui/My%20Font.woff2 HTTP/1.1\r\n{host}"),
            b"",
        );
        assert_eq!((status, body.as_slice()), (200, &[0u8, 1, 2, 255][..]));
        assert_eq!(
            site.url("ui/My Font.woff2"),
            format!("http://127.0.0.1:{}/ui/My%20Font.woff2", site.port)
        );
        let (status, body) = request(
            site.port,
            &format!("GET /__nui/jquery.js HTTP/1.1\r\n{host}"),
            b"",
        );
        assert!(status == 200 && body.starts_with(b"/*! jQuery"));
        for (head, expected) in [
            (format!("GET /ui/missing.css HTTP/1.1\r\n{host}"), 404),
            (format!("GET /../secret HTTP/1.1\r\n{host}"), 404),
            (format!("GET /ui/%zz HTTP/1.1\r\n{host}"), 400),
            (
                "GET /ui/index.html HTTP/1.1\r\nHost: evil.example".to_owned(),
                403,
            ),
            (format!("DELETE /ui/index.html HTTP/1.1\r\n{host}"), 405),
        ] {
            assert_eq!(request(site.port, &head, b"").0, expected, "{head}");
        }
        // The frame holder is a site of its own.
        let root = web.serve_root().unwrap();
        let (status, body) = request(
            root.port,
            &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{}", root.port),
            b"",
        );
        assert!(status == 200 && String::from_utf8(body).unwrap().contains("window.__nui"));
        // A stopped site answers no more.
        let port = site.port;
        drop(site);
        std::thread::sleep(Duration::from_millis(100));
        assert!(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
    }

    #[test]
    fn a_callback_waits_for_the_servers_answer_and_needs_the_pages_token() {
        let (sender, callbacks) = mpsc::channel();
        let web = Web::new(sender).unwrap();
        let (_folder, page) = page("callbacks");
        let site = web.serve_page(page).unwrap();
        let port = site.port;
        let head = |token: &str| {
            format!(
                "POST /__nui/callback/shop/buy HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Nui-Token: {token}"
            )
        };
        // Without the token (another program, a web page elsewhere): refused, never forwarded.
        assert_eq!(request(port, &head("guess"), b"{}").0, 403);
        assert!(callbacks.try_recv().is_err());
        let answering = Arc::clone(&web);
        let server = std::thread::spawn(move || {
            let callback = callbacks.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(
                (
                    callback.resource.as_str(),
                    callback.name.as_str(),
                    &callback.body
                ),
                ("hud", "shop/buy", &serde_json::json!({"item": "medkit"}))
            );
            answering.reply(callback.id, 200, serde_json::json!({"ok": true}));
            // What is not JSON arrives as text, as on FiveM.
            let text = callbacks.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(text.body, serde_json::json!("plain words"));
            answering.reply(
                text.id,
                404,
                serde_json::json!({"error": "no such callback"}),
            );
        });
        let (status, body) = request(port, &head(&web.token), br#"{"item":"medkit"}"#);
        assert_eq!((status, body.as_slice()), (200, &br#"{"ok":true}"#[..]));
        assert_eq!(request(port, &head(&web.token), b"plain words").0, 404);
        server.join().unwrap();
    }
}
