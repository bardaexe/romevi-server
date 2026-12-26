// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A router on 127.0.0.1 that answers searches, serves its description and takes SOAP calls,
//! remembering them: forwarding is asked for, a port taken by another PC is skipped, a forward
//! that was there is kept, and closing takes back only what this server made.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

/// The longest anything here may take on loopback: a bound, never a wait.
const WITHIN: Duration = Duration::from_secs(5);

/// What the fake router was asked, and the ports it says another PC has.
#[derive(Default)]
struct Book {
    calls: Vec<String>,
    taken: Vec<u16>,
    /// Ports forwarded to this PC's server port before the server started.
    ours: Vec<u16>,
}

/// The router: the address searches go to, and its book.
fn router(book: Book) -> (SocketAddr, Arc<Mutex<Book>>) {
    let book = Arc::new(Mutex::new(book));
    let http = TcpListener::bind("127.0.0.1:0").unwrap();
    let web = http.local_addr().unwrap();
    let served = book.clone();
    std::thread::spawn(move || {
        for stream in http.incoming().flatten() {
            serve_http(stream, web, &served);
        }
    });
    let ssdp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let search = ssdp.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 2048];
        while let Ok((_, from)) = ssdp.recv_from(&mut buffer) {
            let answer = format!(
                "HTTP/1.1 200 OK\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\nLOCATION: http://{web}/rootDesc.xml\r\n\r\n"
            );
            let _ = ssdp.send_to(answer.as_bytes(), from);
        }
    });
    (search, book)
}

fn serve_http(stream: std::net::TcpStream, web: SocketAddr, book: &Mutex<Book>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let (mut length, mut action) = (0usize, String::new());
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap(),
            "soapaction" => {
                action = value
                    .trim()
                    .trim_matches('"')
                    .rsplit('#')
                    .next()
                    .unwrap()
                    .to_owned()
            }
            _ => {}
        }
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8(body).unwrap();
    let (status, text) = if first.starts_with("GET") {
        (200, description(web))
    } else {
        answer(&action, &body, &mut book.lock().unwrap())
    };
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 {status} X\r\ncontent-type: text/xml\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
        text.len()
    );
}

fn description(web: SocketAddr) -> String {
    format!(
        "<root><URLBase>http://{web}/</URLBase><device><serviceList><service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType><controlURL>/ctl/IPConn</controlURL></service></serviceList></device></root>"
    )
}

fn answer(action: &str, body: &str, book: &mut Book) -> (u16, String) {
    book.calls.push(action.to_owned());
    let port: u16 = tag(body, "NewExternalPort").map_or(0, |port| port.parse().unwrap());
    match action {
        "GetExternalIPAddress" => (200, "<NewExternalIPAddress>203.0.113.7</NewExternalIPAddress>".into()),
        "AddPortMapping" if book.taken.contains(&port) || book.ours.contains(&port) => (
            500,
            "<UPnPError><errorCode>718</errorCode><errorDescription>ConflictInMappingEntry</errorDescription></UPnPError>".into(),
        ),
        "GetSpecificPortMappingEntry" if book.ours.contains(&port) => (
            200,
            "<NewInternalPort>46060</NewInternalPort><NewInternalClient>127.0.0.1</NewInternalClient>".into(),
        ),
        "GetSpecificPortMappingEntry" => (
            200,
            "<NewInternalPort>46060</NewInternalPort><NewInternalClient>192.168.1.50</NewInternalClient>".into(),
        ),
        _ => (200, String::new()),
    }
}

#[test]
fn the_router_forwards_the_port_and_takes_it_back_on_close() {
    let (search, book) = router(Book::default());
    let mut mapping = open(46060, search, WITHIN).unwrap();
    assert_eq!(mapping.port, 46060);
    assert_eq!(mapping.outside, Some("203.0.113.7".parse().unwrap()));
    mapping.renew().unwrap();
    mapping.close();
    assert_eq!(
        book.lock().unwrap().calls,
        [
            "GetExternalIPAddress",
            "AddPortMapping",
            "AddPortMapping",
            "DeletePortMapping"
        ]
    );
}

#[test]
fn a_port_another_pc_has_is_skipped() {
    let (search, _) = router(Book {
        taken: vec![46060, 46061],
        ..Book::default()
    });
    assert_eq!(open(46060, search, WITHIN).unwrap().port, 46062);
}

#[test]
fn a_forward_that_was_there_is_used_and_left_in_place() {
    let (search, book) = router(Book {
        ours: vec![46060],
        ..Book::default()
    });
    let mapping = open(46060, search, WITHIN).unwrap();
    assert_eq!(mapping.port, 46060);
    mapping.close();
    assert!(
        !book
            .lock()
            .unwrap()
            .calls
            .contains(&"DeletePortMapping".to_owned())
    );
}

#[test]
fn no_router_answering_is_said_so() {
    // A socket nobody reads: the search goes unanswered.
    let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
    let search = silent.local_addr().unwrap();
    assert_eq!(
        open(46060, search, Duration::from_millis(50)).unwrap_err(),
        Problem::NoRouter
    );
}

#[test]
fn a_closed_port_does_not_end_the_search() {
    // Windows tells of a closed port as a failed read of the next answer.
    let closed = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let wait = Duration::from_millis(200);
    let started = std::time::Instant::now();
    assert_eq!(open(46060, closed, wait).unwrap_err(), Problem::NoRouter);
    assert!(started.elapsed() >= wait, "it gave up before its time");
}
