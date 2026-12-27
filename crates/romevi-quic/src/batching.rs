// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! Batched UDP sends (segmentation offload) and what is done once the system refuses them.
//!
//! Some network drivers, VPN adapters and their filters accept the socket option for batched
//! sends and then refuse every batch with "invalid argument". Without a way back, every
//! transmit QUIC batches would be lost for good: bulk data (a download, a join's first burst)
//! would never get through. A link that sees such a refusal sends that batch one datagram at a
//! time, and from then on asks QUIC for single datagrams only.
//!
//! On Linux the socket library already stops batching by itself after such an error, but it
//! still loses the batch that failed; the step here sends that batch again, one by one.

use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::link::Packet;

/// Windows' "invalid argument" (`WSAEINVAL`), what a refused batched `WSASendMsg` returns.
const WINDOWS_INVALID_ARGUMENT: i32 = 10022;
/// Unix's "invalid argument" (`EINVAL`), what a refused batched `sendmsg` returns.
const UNIX_INVALID_ARGUMENT: i32 = 22;

/// Whether a link may still hand the system several datagrams in one send.
#[derive(Default)]
pub(crate) struct Batching {
    /// Set once the system refused a batch: never cleared while the link lives.
    off: AtomicBool,
}

impl Batching {
    /// Whether batched sends were refused.
    pub(crate) fn is_off(&self) -> bool {
        self.off.load(Ordering::Relaxed)
    }

    /// Sends `packet` with `send`. A batch is sent one datagram at a time when batching is
    /// already off, or when the system refuses it (batching is then turned off, and that is
    /// said once). Any other failure is returned as it is.
    pub(crate) fn send(
        &self,
        packet: &Packet<'_>,
        mut send: impl FnMut(&Packet<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        let Some(size) = batch_size(packet) else {
            return send(packet);
        };
        if self.is_off() {
            return one_by_one(packet, size, send);
        }
        match send(packet) {
            Err(error) if is_refusal(&error) => {
                self.turn_off(&error);
                one_by_one(packet, size, send)
            }
            result => result,
        }
    }

    /// Batching stops; the first time, the log says why.
    fn turn_off(&self, error: &io::Error) {
        if !self.off.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "the system refused batched UDP sends ({error}): sending one packet at a time"
            );
        }
    }
}

/// Sends `packet` with `send` one datagram at a time, for a link that never batches.
pub(crate) fn singly(
    packet: &Packet<'_>,
    mut send: impl FnMut(&Packet<'_>) -> io::Result<()>,
) -> io::Result<()> {
    match batch_size(packet) {
        Some(size) => one_by_one(packet, size, send),
        None => send(packet),
    }
}

/// The size of each datagram of `packet` when it carries more than one.
fn batch_size(packet: &Packet<'_>) -> Option<usize> {
    packet
        .segment_size
        .filter(|&size| size > 0 && packet.contents.len() > size)
}

/// Whether `error` is the system refusing a batched send: "invalid argument".
fn is_refusal(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::InvalidInput
        || matches!(
            error.raw_os_error(),
            Some(WINDOWS_INVALID_ARGUMENT | UNIX_INVALID_ARGUMENT)
        )
}

/// Sends the datagrams of `packet`, `size` bytes each, one at a time. A failure of the first
/// is returned (nothing went out, so it may be sent again whole); once one went out, a failure
/// loses the rest as UDP loses packets, and the batch is never sent twice.
fn one_by_one(
    packet: &Packet<'_>,
    size: usize,
    mut send: impl FnMut(&Packet<'_>) -> io::Result<()>,
) -> io::Result<()> {
    for (index, contents) in packet.contents.chunks(size).enumerate() {
        let single = Packet {
            destination: packet.destination,
            source: packet.source,
            ecn: packet.ecn,
            contents,
            segment_size: None,
        };
        match send(&single) {
            Ok(()) => {}
            Err(error) if index == 0 => return Err(error),
            Err(_) => return Ok(()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr};

    /// The bytes of each datagram in a test batch.
    const SEGMENT: usize = 4;
    /// Datagrams in a test batch.
    const SEGMENTS: usize = 3;

    fn batch(contents: &[u8]) -> Packet<'_> {
        Packet {
            destination: SocketAddr::from((Ipv4Addr::LOCALHOST, 1)),
            source: None,
            ecn: None,
            contents,
            segment_size: Some(SEGMENT),
        }
    }

    /// A sender that refuses every batch with `refusal` and records every single datagram.
    fn refusing(
        refusal: fn() -> io::Error,
        sent: &mut Vec<Vec<u8>>,
    ) -> impl FnMut(&Packet<'_>) -> io::Result<()> + '_ {
        move |packet| match packet.segment_size {
            Some(_) => Err(refusal()),
            None => {
                sent.push(packet.contents.to_vec());
                Ok(())
            }
        }
    }

    fn contents() -> Vec<u8> {
        (0..(SEGMENT * SEGMENTS) as u8).collect()
    }

    #[test]
    fn a_refused_batch_goes_out_one_datagram_at_a_time_and_batching_stops() {
        for refusal in [
            || io::Error::from_raw_os_error(WINDOWS_INVALID_ARGUMENT),
            || io::Error::from_raw_os_error(UNIX_INVALID_ARGUMENT),
            || io::Error::from(io::ErrorKind::InvalidInput),
        ] {
            let batching = Batching::default();
            let data = contents();
            let mut sent = Vec::new();
            let result = batching.send(&batch(&data), refusing(refusal, &mut sent));
            assert!(result.is_ok());
            let expected: Vec<Vec<u8>> = data.chunks(SEGMENT).map(<[u8]>::to_vec).collect();
            assert_eq!(sent, expected, "every datagram once, in order");
            assert!(batching.is_off());
        }
    }

    #[test]
    fn once_off_a_batch_is_never_tried_whole() {
        let batching = Batching::default();
        batching.off.store(true, Ordering::Relaxed);
        let data = contents();
        let mut sent = Vec::new();
        let never = || panic!("a batch was tried whole");
        batching
            .send(&batch(&data), refusing(never, &mut sent))
            .unwrap();
        assert_eq!(sent.len(), SEGMENTS);
    }

    #[test]
    fn another_failure_leaves_batching_on() {
        let batching = Batching::default();
        let data = contents();
        let mut sent = Vec::new();
        let refused = || io::Error::from(io::ErrorKind::ConnectionRefused);
        let result = batching.send(&batch(&data), refusing(refused, &mut sent));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::ConnectionRefused);
        assert!(sent.is_empty());
        assert!(!batching.is_off());
    }

    #[test]
    fn no_room_after_the_first_datagram_loses_the_rest_and_sends_nothing_twice() {
        let batching = Batching::default();
        batching.off.store(true, Ordering::Relaxed);
        let data = contents();
        let mut sent = 0;
        let result = batching.send(&batch(&data), |_| {
            sent += 1;
            match sent {
                1 => Ok(()),
                _ => Err(io::Error::from(io::ErrorKind::WouldBlock)),
            }
        });
        assert!(
            result.is_ok(),
            "the first went out: the batch is not sent again"
        );
        assert_eq!(sent, 2);
    }

    #[test]
    fn no_room_for_the_first_datagram_is_said() {
        let batching = Batching::default();
        batching.off.store(true, Ordering::Relaxed);
        let data = contents();
        let result = batching.send(&batch(&data), |_| {
            Err(io::Error::from(io::ErrorKind::WouldBlock))
        });
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::WouldBlock);
    }

    #[test]
    fn a_single_datagram_is_sent_as_it_is() {
        let batching = Batching::default();
        let data = [1, 2];
        let mut tried = 0;
        let result = batching.send(&batch(&data), |_| {
            tried += 1;
            Err(io::Error::from_raw_os_error(UNIX_INVALID_ARGUMENT))
        });
        assert!(result.is_err());
        assert_eq!(tried, 1);
        assert!(!batching.is_off(), "no batch was refused");
    }
}
