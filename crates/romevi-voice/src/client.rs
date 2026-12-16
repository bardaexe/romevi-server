// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice channel: one stream of the game's connection, speaking the voice protocol.
//!
//! The stream opens with `VOICEJOIN <version>`, which the server answers with
//! `VOICEJOINED <player>` or an `ERROR` line. Then the game asks and the server answers, one
//! line each: `VOICES` (anything for me?) or `VOICE <sequence> <base64>` (my speech, and
//! anything for me?), answered by `VOICES <n>` and its packets.
use std::io::{BufRead, BufReader, Read, Write};

use crate::{
    VoiceError,
    packet::{MAX_LINE, Packet, Received, decimal, parse_reply},
};

/// The most digits a voice protocol version may have.
const MAX_VERSION_DIGITS: usize = 8;

/// A voice channel over a stream that already reaches the server. How long a read or write
/// may wait is the stream's own business.
pub struct Client<S> {
    /// The player whose seat this channel speaks for, as the server said.
    pub player: u64,
    stream: BufReader<S>,
}

impl<S: Read + Write> Client<S> {
    /// Joins voice for the seat the stream's connection holds.
    ///
    /// A `version` that is not 1 to 8 digits is refused before anything is written.
    pub fn attach_over(stream: S, version: &str) -> Result<Self, VoiceError> {
        if version.is_empty()
            || version.len() > MAX_VERSION_DIGITS
            || !version.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(VoiceError::Protocol);
        }
        let mut stream = BufReader::new(stream);
        send(&mut stream, &format!("VOICEJOIN {version}"))?;
        let answer = receive(&mut stream)?;
        let mut fields = answer.split_ascii_whitespace();
        match fields.next() {
            Some("VOICEJOINED") => {
                let player = fields
                    .next()
                    .and_then(decimal)
                    .filter(|&id| id != 0)
                    .ok_or(VoiceError::Frame)?;
                if fields.next().is_some() {
                    return Err(VoiceError::Frame);
                }
                Ok(Self { player, stream })
            }
            Some("ERROR") => Err(match fields.next() {
                Some("version" | "frame") => VoiceError::Protocol,
                Some(_) => VoiceError::Authentication,
                None => VoiceError::Protocol,
            }),
            _ => Err(VoiceError::Protocol),
        }
    }

    /// Sends `packet` (or, with none, only asks) and returns what waits for this player.
    ///
    /// [`VoiceError::Position`] means the server has no world position for the player now;
    /// the channel stays usable.
    pub fn exchange(&mut self, packet: Option<&Packet>) -> Result<Vec<Received>, VoiceError> {
        let request = packet.map_or_else(|| "VOICES".to_owned(), Packet::request);
        send(&mut self.stream, &request)?;
        parse_reply(&receive(&mut self.stream)?)
    }
}

/// Writes one line and its newline.
fn send<S: Write>(stream: &mut BufReader<S>, line: &str) -> Result<(), VoiceError> {
    if line.len() > MAX_LINE || line.contains(['\r', '\n']) {
        return Err(VoiceError::Frame);
    }
    let mut bytes = Vec::with_capacity(line.len() + 1);
    bytes.extend_from_slice(line.as_bytes());
    bytes.push(b'\n');
    let stream = stream.get_mut();
    stream.write_all(&bytes)?;
    stream.flush()?;
    Ok(())
}

/// Reads one line: ASCII, ending in a newline (one carriage return before it is dropped),
/// at most [`MAX_LINE`] bytes before it.
fn receive<S: Read>(stream: &mut BufReader<S>) -> Result<String, VoiceError> {
    let mut line = Vec::new();
    stream
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut line)?;
    if line.pop() != Some(b'\n') {
        // The stream ended, or the line ran past the limit.
        return Err(VoiceError::Frame);
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    if !line.is_ascii() {
        return Err(VoiceError::Frame);
    }
    String::from_utf8(line).map_err(|_| VoiceError::Frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::VecDeque,
        io,
        sync::{Arc, Condvar, Mutex},
        thread,
    };

    /// Bytes one way, and whether the writer is gone.
    #[derive(Default)]
    struct Flow {
        bytes: Mutex<(VecDeque<u8>, bool)>,
        ready: Condvar,
    }

    /// One end of an in-memory two-way stream.
    struct End {
        incoming: Arc<Flow>,
        outgoing: Arc<Flow>,
    }

    fn pair() -> (End, End) {
        let (a, b) = (Arc::<Flow>::default(), Arc::<Flow>::default());
        (
            End {
                incoming: Arc::clone(&a),
                outgoing: Arc::clone(&b),
            },
            End {
                incoming: b,
                outgoing: a,
            },
        )
    }

    impl Read for End {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let mut flow = self.incoming.bytes.lock().unwrap();
            while flow.0.is_empty() && !flow.1 {
                flow = self.incoming.ready.wait(flow).unwrap();
            }
            let n = buf.len().min(flow.0.len());
            for (slot, byte) in buf.iter_mut().zip(flow.0.drain(..n)) {
                *slot = byte;
            }
            Ok(n)
        }
    }

    impl Write for End {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.outgoing.bytes.lock().unwrap().0.extend(buf);
            self.outgoing.ready.notify_all();
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for End {
        fn drop(&mut self) {
            for flow in [&self.incoming, &self.outgoing] {
                flow.bytes.lock().unwrap().1 = true;
                flow.ready.notify_all();
            }
        }
    }

    /// A server that expects each `(line, answer)` in turn and returns what it read.
    fn fake_server(script: Vec<(&'static str, &'static str)>) -> (End, thread::JoinHandle<()>) {
        let (ours, theirs) = pair();
        let server = thread::spawn(move || {
            let mut stream = BufReader::new(theirs);
            for (expected, answer) in script {
                assert_eq!(receive(&mut stream).unwrap(), expected);
                send(&mut stream, answer).unwrap();
            }
        });
        (ours, server)
    }

    #[test]
    fn the_channel_survives_a_position_gap() {
        let (stream, server) = fake_server(vec![
            ("VOICEJOIN 17", "VOICEJOINED 1"),
            ("VOICES", "ERROR voice-position"),
            ("VOICES", "VOICES 0"),
        ]);
        let mut client = Client::attach_over(stream, "17").unwrap();
        assert_eq!(client.player, 1);
        assert!(matches!(client.exchange(None), Err(VoiceError::Position)));
        assert!(client.exchange(None).unwrap().is_empty());
        server.join().unwrap();
    }

    #[test]
    fn a_refusal_says_why() {
        for (answer, refused) in [
            ("ERROR key", "authentication"),
            ("ERROR launcher", "authentication"),
            ("ERROR voice-off", "authentication"),
            ("ERROR version", "protocol"),
            ("ERROR frame", "protocol"),
            ("HELLO", "protocol"),
        ] {
            let (stream, server) = fake_server(vec![("VOICEJOIN 18", answer)]);
            let error = Client::attach_over(stream, "18").err().unwrap();
            let kind = match error {
                VoiceError::Authentication => "authentication",
                VoiceError::Protocol => "protocol",
                _ => "other",
            };
            assert_eq!(kind, refused, "{answer}");
            server.join().unwrap();
        }
        // A bad version is refused before anything goes out: nobody answers this stream.
        for version in ["", "123456789", "1a", "-1", " 18"] {
            let (stream, theirs) = pair();
            assert!(
                matches!(
                    Client::attach_over(stream, version),
                    Err(VoiceError::Protocol)
                ),
                "{version:?}"
            );
            assert!(theirs.incoming.bytes.lock().unwrap().0.is_empty());
        }
    }

    #[test]
    fn a_bad_welcome_is_malformed() {
        for answer in [
            "VOICEJOINED",
            "VOICEJOINED 0",
            "VOICEJOINED 3 4",
            "VOICEJOINED x",
        ] {
            let (stream, server) = fake_server(vec![("VOICEJOIN 18", answer)]);
            assert!(
                matches!(Client::attach_over(stream, "18"), Err(VoiceError::Frame)),
                "{answer}"
            );
            server.join().unwrap();
        }
    }

    #[test]
    fn lines_are_bounded_both_ways() {
        // A packet goes out as its request, and a reply line may end in CR LF.
        let (ours, theirs) = pair();
        let server = thread::spawn(move || {
            let mut stream = BufReader::new(theirs);
            assert_eq!(receive(&mut stream).unwrap(), "VOICEJOIN 18");
            send(&mut stream, "VOICEJOINED 9").unwrap();
            assert_eq!(receive(&mut stream).unwrap(), "VOICE 3 AQID");
            stream
                .get_mut()
                .write_all(b"VOICES 1 7:2:AQID\r\n")
                .unwrap();
            assert_eq!(receive(&mut stream).unwrap(), "VOICES");
            let long = format!("VOICES 0{}\n", " ".repeat(MAX_LINE));
            stream.get_mut().write_all(long.as_bytes()).unwrap();
        });
        let mut client = Client::attach_over(ours, "18").unwrap();
        let packet = Packet::new(3, vec![1, 2, 3]).unwrap();
        let received = client.exchange(Some(&packet)).unwrap();
        assert_eq!(received[0].speaker, 7);
        assert!(matches!(client.exchange(None), Err(VoiceError::Frame)));
        server.join().unwrap();

        // A stream that ends before the newline.
        let (ours, theirs) = pair();
        let server = thread::spawn(move || {
            let mut stream = BufReader::new(theirs);
            receive(&mut stream).unwrap();
            stream.get_mut().write_all(b"VOICEJOINED 1").unwrap();
        });
        assert!(matches!(
            Client::attach_over(ours, "18"),
            Err(VoiceError::Frame)
        ));
        server.join().unwrap();
    }
}
