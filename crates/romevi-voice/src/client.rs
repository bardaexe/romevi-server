// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The voice channel: datagrams of the `VOICE` lane of the game's connection to the server. A
//! frame of speech goes out as soon as it is captured, from the thread that captured it; frames
//! of others are taken as they arrive. Nothing is asked for and nothing is sent again.
use std::{io, sync::Arc, time::Duration};

use romevi_session::datagram::voice;

use crate::{
    VoiceError,
    packet::{Packet, Received},
    state::Counters,
};

/// What carries the datagrams: the game's connection (its `VOICE` lane), shared by the worker
/// that sends and the one that receives.
pub trait Transport: Send + Sync + 'static {
    /// Sends one datagram.
    fn send(&self, datagram: &[u8]) -> io::Result<()>;
    /// The datagrams of the lane, oldest first: those that came already, or else the first to
    /// come within `wait` with those right behind it. Empty when none came in time.
    fn receive(&self, wait: Duration) -> io::Result<Vec<Vec<u8>>>;
}

/// A voice channel over `T`; clones share it.
pub struct Client<T> {
    transport: Arc<T>,
}

impl<T> Clone for Client<T> {
    fn clone(&self) -> Self {
        Self {
            transport: Arc::clone(&self.transport),
        }
    }
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport: Arc::new(transport),
        }
    }

    /// Sends `packet` (its sequence must not be 0).
    pub fn send(&self, packet: &Packet) -> Result<(), VoiceError> {
        let datagram =
            voice::speak(packet.sequence(), packet.bytes()).map_err(|_| VoiceError::Frame)?;
        self.transport.send(&datagram)?;
        Ok(())
    }

    /// The frames of others, oldest first, waiting up to `wait` for the first. A datagram that
    /// is not one is counted in `counters` as unreadable and dropped.
    pub fn take(&self, wait: Duration, counters: &Counters) -> Result<Vec<Received>, VoiceError> {
        let mut received = Vec::new();
        for datagram in self.transport.receive(wait)? {
            let Some(frame) = read(&datagram) else {
                Counters::add(&counters.unreadable);
                continue;
            };
            Counters::add(&counters.received);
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
        volume: frame.volume,
        effect: frame.effect,
        recordable: frame.recordable,
        packet: Packet::new(frame.sequence, frame.speech.to_vec()).ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::Heard;
    use std::{collections::VecDeque, sync::Mutex};

    /// A transport that keeps what was sent and hands over what a test put in.
    #[derive(Default)]
    struct Loop {
        sent: Mutex<Vec<Vec<u8>>>,
        incoming: Mutex<VecDeque<Vec<u8>>>,
    }

    impl Transport for Arc<Loop> {
        fn send(&self, datagram: &[u8]) -> io::Result<()> {
            self.sent.lock().unwrap().push(datagram.to_vec());
            Ok(())
        }

        fn receive(&self, _wait: Duration) -> io::Result<Vec<Vec<u8>>> {
            Ok(self.incoming.lock().unwrap().drain(..).collect())
        }
    }

    #[test]
    fn speech_goes_out_as_one_datagram_and_others_come_back_read() {
        let network = Arc::new(Loop::default());
        let heard = voice::Relayed {
            speaker: 9,
            heard: Heard::Near {
                range: 12.0,
                at: [0.0; 3],
            },
            sequence: 4,
            volume: 50,
            effect: 7,
            recordable: true,
            speech: &[5, 6],
        };
        {
            let mut incoming = network.incoming.lock().unwrap();
            incoming.push_back(voice::relay(&heard).unwrap());
            incoming.push_back(b"not voice".to_vec());
        }
        let client = Client::new(Arc::clone(&network));
        client
            .send(&Packet::new(3, vec![1, 2, 3]).unwrap())
            .unwrap();
        assert!(matches!(
            client.send(&Packet::new(0, vec![1]).unwrap()),
            Err(VoiceError::Frame)
        ));
        let counters = Counters::default();
        let got = client.take(Duration::ZERO, &counters).unwrap();
        assert_eq!(
            got,
            [Received {
                speaker: 9,
                heard: Heard::Near {
                    range: 12.0,
                    at: [0.0; 3],
                },
                volume: 50,
                effect: 7,
                recordable: true,
                packet: Packet::new(4, vec![5, 6]).unwrap(),
            }]
        );
        let unreadable = counters
            .unreadable
            .load(std::sync::atomic::Ordering::Relaxed);
        assert_eq!(unreadable, 1);
        assert_eq!(
            *network.sent.lock().unwrap(),
            [voice::speak(3, &[1, 2, 3]).unwrap()]
        );
    }
}
