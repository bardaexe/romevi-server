// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice channel: datagrams of the `VOICE` lane of the game's connection to the server. A
//! frame of speech goes out as soon as it is captured; frames of others come as the server
//! hands them on. Nothing is asked for and nothing is sent again.
use std::io;

use romevi_session::datagram::voice;

use crate::{
    VoiceError,
    packet::{Packet, Received},
};

/// What carries the datagrams: the game's connection (its `VOICE` lane).
pub trait Transport {
    /// Sends one datagram.
    fn send(&mut self, datagram: &[u8]) -> io::Result<()>;
    /// The datagrams of the lane that came since the last call, oldest first.
    fn receive(&mut self) -> io::Result<Vec<Vec<u8>>>;
}

/// A voice channel over `T`.
pub struct Client<T> {
    transport: T,
    /// Datagrams that came and could not be read, since the channel was made.
    pub unreadable: u64,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            unreadable: 0,
        }
    }

    /// Sends `packet` (its sequence must not be 0).
    pub fn send(&mut self, packet: &Packet) -> Result<(), VoiceError> {
        let datagram =
            voice::speak(packet.sequence(), packet.bytes()).map_err(|_| VoiceError::Frame)?;
        self.transport.send(&datagram)?;
        Ok(())
    }

    /// The frames of others that came since the last call, oldest first. A datagram that is not
    /// one is counted in [`Client::unreadable`] and dropped.
    pub fn take(&mut self) -> Result<Vec<Received>, VoiceError> {
        let mut received = Vec::new();
        for datagram in self.transport.receive()? {
            let Some(frame) = read(&datagram) else {
                self.unreadable += 1;
                continue;
            };
            received.push(frame);
        }
        Ok(received)
    }
}

/// A datagram the server handed on, read.
fn read(datagram: &[u8]) -> Option<Received> {
    let frame = voice::relayed(datagram).ok()?;
    Some(Received {
        speaker: frame.speaker,
        heard: frame.heard,
        packet: Packet::new(frame.sequence, frame.speech.to_vec()).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::Heard;
    use std::collections::VecDeque;

    /// A transport that keeps what was sent and hands over what a test put in.
    #[derive(Default)]
    struct Loop {
        sent: Vec<Vec<u8>>,
        incoming: VecDeque<Vec<u8>>,
    }

    impl Transport for &mut Loop {
        fn send(&mut self, datagram: &[u8]) -> io::Result<()> {
            self.sent.push(datagram.to_vec());
            Ok(())
        }

        fn receive(&mut self) -> io::Result<Vec<Vec<u8>>> {
            Ok(self.incoming.drain(..).collect())
        }
    }

    #[test]
    fn speech_goes_out_as_one_datagram_and_others_come_back_read() {
        let mut network = Loop::default();
        let heard = voice::Relayed {
            speaker: 9,
            heard: Heard::Near { range: 12.0 },
            sequence: 4,
            speech: &[5, 6],
        };
        network.incoming.push_back(voice::relay(&heard).unwrap());
        network.incoming.push_back(b"not voice".to_vec());
        let mut client = Client::new(&mut network);
        client
            .send(&Packet::new(3, vec![1, 2, 3]).unwrap())
            .unwrap();
        assert!(matches!(
            client.send(&Packet::new(0, vec![1]).unwrap()),
            Err(VoiceError::Frame)
        ));
        let got = client.take().unwrap();
        assert_eq!(
            got,
            [Received {
                speaker: 9,
                heard: Heard::Near { range: 12.0 },
                packet: Packet::new(4, vec![5, 6]).unwrap(),
            }]
        );
        assert_eq!(client.unreadable, 1);
        assert_eq!(network.sent, [voice::speak(3, &[1, 2, 3]).unwrap()]);
    }
}
