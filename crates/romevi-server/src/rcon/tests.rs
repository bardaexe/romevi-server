// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! RCON as a tool meets it, over the real port: signing in, running commands, and what somebody
//! without the password can try.
use super::{messages, tls};
use crate::identity::{
    attempts::MOST_WRONG,
    rcon_password::{Bytes, Exchange, RconPassword, draw, random},
};
use rustls::{
    ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{WebPkiSupportedAlgorithms, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::Arc,
};

const PASSWORD: &str = "seven lazy otters";

/// A server with RCON on a free port, its password drawn in few rounds.
fn server() -> (crate::Server, SocketAddr) {
    let server = crate::Server::bind(crate::ServerOptions {
        listen: "127.0.0.1:0".parse().unwrap(),
        capacity: 4,
        key: String::new(),
    })
    .unwrap();
    let password = Arc::new(RconPassword::new(PASSWORD, 2).unwrap());
    let _ = server.shared.operators.password.set(password);
    let address = server.open_rcon("127.0.0.1:0".parse().unwrap()).unwrap();
    (server, address)
}

/// Takes any certificate, as a tool may: the proofs are over it.
#[derive(Debug)]
struct Any(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for Any {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.3 only".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signed: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, certificate, signed, &self.0)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.supported_schemes()
    }
}

/// A tool's side of a connection.
struct Tool(BufReader<StreamOwned<ClientConnection, TcpStream>>);

impl Tool {
    fn connect(address: SocketAddr) -> Self {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let any = Any(provider.signature_verification_algorithms);
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(any))
            .with_no_client_auth();
        let name = ServerName::try_from("romevi-rcon").unwrap();
        let connection = ClientConnection::new(Arc::new(config), name).unwrap();
        let stream = TcpStream::connect(address).unwrap();
        Self(BufReader::new(StreamOwned::new(connection, stream)))
    }

    fn say(&mut self, words: &Value) {
        writeln!(self.0.get_mut(), "{words}").unwrap();
        self.0.get_mut().flush().unwrap();
    }

    fn hear(&mut self) -> Value {
        let mut line = String::new();
        self.0.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or(Value::Null)
    }

    /// Says `words` and hears the answer, the log's lines left aside.
    fn ask(&mut self, words: &Value) -> Value {
        self.say(words);
        loop {
            let heard = self.hear();
            if heard["t"] != "log" {
                return heard;
            }
        }
    }

    fn certificate(&self) -> Bytes {
        let connection = &self.0.get_ref().conn;
        tls::hash(&connection.peer_certificates().unwrap()[0])
    }

    /// The server's first words, answered with a proof made of `password`; what it says to that,
    /// and the proof the server owes.
    fn sign_in(&mut self, password: &str) -> (Value, String, Value) {
        let hello = self.hear();
        assert_eq!(hello["t"], "hello", "{hello}");
        let bytes = |name: &str| messages::bytes(hello[name].as_str().unwrap()).unwrap();
        let rounds = u32::try_from(hello["rounds"].as_u64().unwrap()).unwrap();
        let key = draw(password, &bytes("salt"), rounds);
        let nonce = random();
        let certificate = self.certificate();
        let exchange = Exchange {
            client_nonce: &nonce,
            server_nonce: &bytes("nonce"),
            certificate: &certificate,
        };
        let login = json!({
            "t": "login",
            "nonce": messages::text(&nonce),
            "proof": messages::text(&exchange.of_client(&key)),
            "as": "a test",
        });
        let owed = messages::text(&exchange.of_server(&key));
        (self.ask(&login), owed, login)
    }

    /// Whether the server closed the connection and said nothing more.
    fn closed(&mut self) -> bool {
        let mut rest = Vec::new();
        // The end may come as a clean one or as a reset.
        let _ = self.0.read_to_end(&mut rest);
        rest.is_empty()
    }
}

fn signed_in(address: SocketAddr) -> Tool {
    let mut tool = Tool::connect(address);
    let (welcome, ..) = tool.sign_in(PASSWORD);
    assert_eq!(welcome["t"], "welcome", "{welcome}");
    tool
}

#[test]
fn a_tool_with_the_password_uses_the_console() {
    let (server, address) = server();
    let mut tool = Tool::connect(address);
    let (welcome, owed, _) = tool.sign_in(PASSWORD);
    assert_eq!(welcome["t"], "welcome");
    assert_eq!(welcome["proof"], owed, "the server knows the password too");
    let ran = tool.ask(&json!({"t": "run", "id": 7, "line": "sv_hostname By a tool"}));
    assert_eq!((&ran["id"], &ran["ok"]), (&json!(7), &json!(true)), "{ran}");
    assert_eq!(server.shared.name(), "By a tool");
    let status = tool.ask(&json!({"t": "status", "id": 8}));
    assert_eq!(
        (&status["name"], &status["slots"]),
        (&json!("By a tool"), &json!(4))
    );
    let list = tool.ask(&json!({"t": "resources", "id": 9}));
    assert_eq!(list["resources"], json!([]));
    let started = tool.ask(&json!({"t": "resource", "id": 10, "do": "restart", "name": "hud"}));
    assert_eq!(
        started["ok"],
        json!(false),
        "no resources run here: {started}"
    );
    let two = tool.ask(&json!({"t": "resource", "id": 11, "do": "stop", "name": "a b"}));
    assert_eq!(two["ok"], json!(false));
    tool.say(&json!({"t": "bye"}));
    assert!(tool.closed());
}

#[test]
fn a_tool_follows_the_log() {
    let (_server, address) = server();
    let mut tool = signed_in(address);
    tool.say(&json!({"t": "log", "id": 1, "on": true}));
    crate::log::write(
        crate::log::Level::Info,
        "script",
        format_args!("a line only this test writes"),
    );
    loop {
        let heard = tool.hear();
        assert!(!heard.is_null(), "the connection ended");
        let lines = heard["entries"].as_array().cloned().unwrap_or_default();
        if lines
            .iter()
            .any(|line| line["message"] == "a line only this test writes")
        {
            return;
        }
    }
}

#[test]
fn guessing_ends_with_the_address_locked() {
    let (server, address) = server();
    for _ in 1..MOST_WRONG {
        let mut tool = Tool::connect(address);
        let (said, ..) = tool.sign_in("otters lazy seven");
        assert_eq!(said, json!({"t": "refused", "why": "password"}));
        assert!(tool.closed(), "one guess a connection");
    }
    let (said, ..) = Tool::connect(address).sign_in("otters lazy seven");
    assert_eq!(said["why"], "locked");
    // From now on there is nothing to answer, whoever knows the password.
    let mut late = Tool::connect(address);
    let refused = late.hear();
    assert_eq!(refused["why"], "locked");
    assert!(refused["retry"].as_u64().unwrap() > 0);
    assert!(late.closed());
    drop(server);
}

#[test]
fn a_sign_in_heard_once_is_worth_nothing_again() {
    let (_server, address) = server();
    let mut tool = Tool::connect(address);
    let (welcome, _, login) = tool.sign_in(PASSWORD);
    assert_eq!(welcome["t"], "welcome");
    let mut replay = Tool::connect(address);
    assert_eq!(replay.hear()["t"], "hello");
    assert_eq!(replay.ask(&login)["why"], "password");
}

#[test]
fn nothing_runs_before_the_sign_in() {
    let (server, address) = server();
    let before = server.shared.name();
    for words in [
        json!({"t": "run", "id": 1, "line": "sv_hostname Taken"}),
        json!({"t": "login", "nonce": "", "proof": ""}),
        json!({"t": "login", "nonce": messages::text(&random()), "proof": "AAAA"}),
        json!([1, 2]),
    ] {
        let mut tool = Tool::connect(address);
        assert_eq!(tool.hear()["t"], "hello");
        assert_eq!(tool.ask(&words)["why"], "form", "{words}");
        assert!(tool.closed());
    }
    assert_eq!(server.shared.name(), before);
}

#[test]
fn an_oversized_line_ends_the_connection() {
    let (_server, address) = server();
    let mut tool = Tool::connect(address);
    assert_eq!(tool.hear()["t"], "hello");
    let _ = tool.0.get_mut().write_all(&vec![b'x'; 64 * 1024]);
    let _ = tool.0.get_mut().flush();
    assert!(tool.closed());
    // Signed in, a longer line is fine, and one without end is not.
    let mut tool = signed_in(address);
    let long = "x".repeat(4 * 1024);
    let ran = tool.ask(&json!({"t": "run", "id": 1, "line": long}));
    assert_eq!(ran["ok"], json!(false));
    let _ = tool.0.get_mut().write_all(&vec![b'x'; 64 * 1024]);
    let _ = tool.0.get_mut().flush();
    assert!(tool.closed());
}

#[test]
fn a_development_server_is_never_open_to_other_machines() {
    let (server, _) = server();
    server.develop().unwrap();
    // An address no machine has: nothing is opened, whatever the answer.
    let error = server
        .open_rcon("192.0.2.1:0".parse().unwrap())
        .unwrap_err();
    assert!(error.to_string().contains("this PC only"));
}

#[test]
fn the_settings_say_where_tools_connect() {
    let read = |listen: &str| {
        let variables = [("rcon_listen".to_owned(), listen.to_owned())];
        super::RconSettings::read(&variables, None).map(|settings| settings.listen)
    };
    let default = super::RconSettings::read(&[], None).unwrap();
    assert!(default.listen.unwrap().ip().is_loopback());
    assert!(default.check().is_ok(), "no password: RCON is off");
    assert_eq!(read("").unwrap(), None);
    assert_eq!(read("0.0.0.0:5000").unwrap().unwrap().port(), 5000);
    assert!(read("everywhere").is_err());
    let weak = super::Typed::new("hunter2".into());
    let weak = super::RconSettings::read(&[], Some(weak)).unwrap();
    let why = weak.check().unwrap_err().to_string();
    assert!(!why.contains("hunter2"), "{why}");
}
