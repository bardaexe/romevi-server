// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

#![allow(dead_code)]
use std::{
    net::{SocketAddr, UdpSocket},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use romevi_quic::{Config, Connection, Endpoint, Identity, Stream};

pub fn identity(seed: u8) -> Identity {
    Identity::from_seed(&[seed; 32]).expect("identity")
}

pub fn loopback() -> SocketAddr {
    "127.0.0.1:0".parse().unwrap()
}

/// A server on 127.0.0.1 that echoes every stream and every datagram.
pub fn echo_server(config: Config) -> (Endpoint, Identity, SocketAddr) {
    let identity = identity(1);
    let endpoint = Endpoint::server(loopback(), &identity, config).expect("server");
    let address = endpoint.local_addr().unwrap();
    serve_echo(&endpoint);
    (endpoint, identity, address)
}

pub fn serve_echo(endpoint: &Endpoint) {
    let accepting = endpoint.clone();
    std::thread::spawn(move || {
        while let Ok(connection) = accepting.accept(None) {
            std::thread::spawn(move || echo_streams(connection));
        }
    });
    let datagrams = endpoint.clone();
    std::thread::spawn(move || {
        while let Ok((connection, data)) = datagrams.recv_datagram(None) {
            let _ = connection.send_datagram(&data);
        }
    });
}

/// As [`serve_echo`], and every connection accepted is also handed to the receiver returned.
pub fn serve_echo_reporting(endpoint: &Endpoint) -> std::sync::mpsc::Receiver<Connection> {
    let (sender, receiver) = std::sync::mpsc::channel();
    let accepting = endpoint.clone();
    std::thread::spawn(move || {
        while let Ok(connection) = accepting.accept(None) {
            let _ = sender.send(connection.clone());
            std::thread::spawn(move || echo_streams(connection));
        }
    });
    let datagrams = endpoint.clone();
    std::thread::spawn(move || {
        while let Ok((connection, data)) = datagrams.recv_datagram(None) {
            let _ = connection.send_datagram(&data);
        }
    });
    receiver
}

fn echo_streams(connection: Connection) {
    while let Ok(stream) = connection.accept_bi(None) {
        std::thread::spawn(move || echo_stream(stream));
    }
}

fn echo_stream(stream: Stream) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match stream.read(&mut buf, None) {
            Ok(0) => {
                let _ = stream.finish();
                return;
            }
            Ok(read) => {
                if stream.write_all(&buf[..read], None).is_err() {
                    return;
                }
            }
            Err(_) => return,
        }
    }
}

/// Reads until the end of the stream.
pub fn read_to_end(stream: &Stream, deadline: Option<Instant>) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let read = stream.read(&mut buf, deadline)?;
        if read == 0 {
            return Ok(out);
        }
        out.extend_from_slice(&buf[..read]);
    }
}

/// Writes `data` on a new stream from another thread, finishes, and reads the echo back.
pub fn echo_through(connection: &Connection, data: &[u8], limit: Duration) -> Vec<u8> {
    let deadline = Some(Instant::now() + limit);
    let stream = Arc::new(connection.open_bi(deadline).expect("open"));
    let writer = {
        let stream = stream.clone();
        let data = data.to_vec();
        std::thread::spawn(move || {
            stream.write_all(&data, deadline).expect("write");
            stream.finish().expect("finish");
        })
    };
    let echoed = read_to_end(&stream, deadline).expect("read");
    writer.join().unwrap();
    echoed
}

/// A pattern that shows any reordering or loss.
pub fn pattern(len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u32).wrapping_mul(2_654_435_761).to_le_bytes()[1])
        .collect()
}

/// A UDP relay on 127.0.0.1 between one client and a server; it can turn silent or vanish.
pub struct Relay {
    pub address: SocketAddr,
    pub silent: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Relay {
    pub fn start(server: SocketAddr) -> Self {
        let socket = UdpSocket::bind(loopback()).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let address = socket.local_addr().unwrap();
        let silent = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (silent, stop) = (silent.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut client = None;
                let mut buf = vec![0u8; 65536];
                while !stop.load(Ordering::Acquire) {
                    let Ok((read, from)) = socket.recv_from(&mut buf) else {
                        continue;
                    };
                    if silent.load(Ordering::Acquire) {
                        continue;
                    }
                    if from == server {
                        if let Some(client) = client {
                            let _ = socket.send_to(&buf[..read], client);
                        }
                    } else {
                        client = Some(from);
                        let _ = socket.send_to(&buf[..read], server);
                    }
                }
            })
        };
        Self {
            address,
            silent,
            stop,
            thread: Some(thread),
        }
    }

    /// Closes the relay's socket: the server's packets now meet a closed port.
    pub fn vanish(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.join().unwrap();
        }
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.vanish();
    }
}
