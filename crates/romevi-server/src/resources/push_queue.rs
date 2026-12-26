// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What waits for one push stream to write it: the channel the server's orders and the
//! resources' packets go in, with what is in it counted.
//!
//! A push stream writes as fast as its game reads. A write that cannot go on for
//! `romevi_session::FRAME_TIMEOUT` ends the stream, but a game that reads a little at a time,
//! or a line slower than what the server has for it, keeps every write going while more waits
//! behind them. So the channel counts its messages and their bytes: past
//! [`MAX_WAITING_MESSAGES`] or [`MAX_WAITING_BYTES`] it takes nothing more, and the stream ends
//! as soon as it is between two writes ([`PushReceiver::fell_behind`]). The game opens its push
//! stream again and is sent its state anew, as after any lost stream.

use super::Outgoing;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};
use std::time::Duration;

/// The most messages that wait for one push stream. A join's burst is a message per order the
/// resources queued and a few per player shown; a game that keeps up never comes near.
pub(crate) const MAX_WAITING_MESSAGES: usize = 16 * 1024;
/// The most bytes that wait for one push stream: four times what the resources may hold back
/// for one game (`romevi_session::packet::MAX_PENDING_BYTES`).
pub(crate) const MAX_WAITING_BYTES: usize = 4 * romevi_session::packet::MAX_PENDING_BYTES;

/// What is in one push stream's channel, as both of its ends count it.
#[derive(Default)]
struct Waiting {
    messages: AtomicUsize,
    bytes: AtomicUsize,
    /// A message was refused: the stream fell behind.
    full: AtomicBool,
    /// Wakes the lane that writes the stream, once one does.
    wake: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

/// How much waited when a push stream fell behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Behind {
    pub(crate) messages: usize,
    pub(crate) bytes: usize,
}

/// The sending end of a push stream's channel; cloned for each part of the server that sends.
#[derive(Clone)]
pub(crate) struct PushSender {
    to: mpsc::Sender<Outgoing>,
    waiting: Arc<Waiting>,
}

/// The push stream's own end of its channel.
pub(crate) struct PushReceiver {
    from: mpsc::Receiver<Outgoing>,
    waiting: Arc<Waiting>,
}

/// A new push stream's channel.
pub(crate) fn channel() -> (PushSender, PushReceiver) {
    let (to, from) = mpsc::channel();
    let waiting = Arc::new(Waiting::default());
    let sender = PushSender {
        to,
        waiting: Arc::clone(&waiting),
    };
    (sender, PushReceiver { from, waiting })
}

/// The bytes a message counts for.
fn size(message: &Outgoing) -> usize {
    match message {
        Outgoing::Packets(bytes) => bytes.len(),
        Outgoing::World | Outgoing::Unlocks => 0,
    }
}

impl PushSender {
    /// Put `message` in, as `mpsc::Sender::send` does. Refused (handed back) when the stream is
    /// gone, or when it would take the channel past either limit: then nothing more is taken
    /// and the stream ends at its next look ([`PushReceiver::fell_behind`]).
    pub(crate) fn send(&self, message: Outgoing) -> Result<(), mpsc::SendError<Outgoing>> {
        let waiting = &self.waiting;
        let bytes = size(&message);
        let messages = waiting.messages.fetch_add(1, Ordering::AcqRel) + 1;
        let total = waiting.bytes.fetch_add(bytes, Ordering::AcqRel) + bytes;
        let over = messages > MAX_WAITING_MESSAGES || total > MAX_WAITING_BYTES;
        if over || waiting.full.load(Ordering::Acquire) {
            waiting.full.store(true, Ordering::Release);
            self.taken_back(bytes);
            return Err(mpsc::SendError(message));
        }
        self.to
            .send(message)
            .inspect_err(|_| self.taken_back(bytes))?;
        if let Some(wake) = waiting.wake.get() {
            wake();
        }
        Ok(())
    }

    /// Whether what is put in comes out of `receiver`.
    pub(crate) fn feeds(&self, receiver: &PushReceiver) -> bool {
        Arc::ptr_eq(&self.waiting, &receiver.waiting)
    }

    /// From now on `wake` is called for every message put in, and once now for those that are
    /// in already. It must neither block nor send.
    pub(crate) fn wakes(&self, wake: impl Fn() + Send + Sync + 'static) {
        let _ = self.waiting.wake.set(Box::new(wake));
        if let Some(wake) = self.waiting.wake.get() {
            wake();
        }
    }

    /// A message counted in but not put in the channel.
    fn taken_back(&self, bytes: usize) {
        self.waiting.messages.fetch_sub(1, Ordering::AcqRel);
        self.waiting.bytes.fetch_sub(bytes, Ordering::AcqRel);
    }
}

impl PushReceiver {
    /// The next message, waiting at most `timeout`, as `mpsc::Receiver::recv_timeout` does.
    pub(crate) fn recv_timeout(
        &self,
        timeout: Duration,
    ) -> Result<Outgoing, mpsc::RecvTimeoutError> {
        self.from
            .recv_timeout(timeout)
            .inspect(|message| self.taken(message))
    }

    /// The next message if one waits, as `mpsc::Receiver::try_recv` does.
    #[cfg(test)]
    pub(crate) fn try_recv(&self) -> Result<Outgoing, mpsc::TryRecvError> {
        self.from.try_recv().inspect(|message| self.taken(message))
    }

    /// Every message that waits now.
    #[cfg(test)]
    pub(crate) fn try_iter(&self) -> impl Iterator<Item = Outgoing> + '_ {
        std::iter::from_fn(|| self.try_recv().ok())
    }

    /// The stream fell behind: a message was refused, and this much still waits.
    pub(crate) fn fell_behind(&self) -> Option<Behind> {
        let waiting = &self.waiting;
        waiting.full.load(Ordering::Acquire).then(|| Behind {
            messages: waiting.messages.load(Ordering::Acquire),
            bytes: waiting.bytes.load(Ordering::Acquire),
        })
    }

    fn taken(&self, message: &Outgoing) {
        self.waiting.messages.fetch_sub(1, Ordering::AcqRel);
        self.waiting
            .bytes
            .fetch_sub(size(message), Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(bytes: usize) -> Outgoing {
        Outgoing::Packets(vec![b'x'; bytes])
    }

    #[test]
    fn a_stream_that_keeps_up_is_never_behind() {
        let (sender, receiver) = channel();
        for _ in 0..4 * MAX_WAITING_MESSAGES {
            sender.send(packet(64)).unwrap();
            receiver.try_recv().unwrap();
        }
        assert_eq!(receiver.fell_behind(), None);
    }

    #[test]
    fn too_many_messages_waiting_are_refused_and_the_stream_is_behind() {
        let (sender, receiver) = channel();
        for _ in 0..MAX_WAITING_MESSAGES {
            sender.send(Outgoing::World).unwrap();
        }
        assert_eq!(receiver.fell_behind(), None);
        assert!(sender.send(Outgoing::World).is_err());
        let behind = Behind {
            messages: MAX_WAITING_MESSAGES,
            bytes: 0,
        };
        assert_eq!(receiver.fell_behind(), Some(behind));
        // Once behind, nothing more is taken, even with room again.
        receiver.try_recv().unwrap();
        assert!(sender.send(Outgoing::World).is_err());
    }

    #[test]
    fn too_many_bytes_waiting_are_refused() {
        let (sender, receiver) = channel();
        let piece = romevi_session::packet::MAX_PACKET;
        let fit = MAX_WAITING_BYTES / piece;
        for _ in 0..fit {
            sender.send(packet(piece)).unwrap();
        }
        assert!(sender.send(packet(1)).is_err());
        let behind = receiver.fell_behind().unwrap();
        assert_eq!(behind.bytes, fit * piece);
        assert_eq!(behind.messages, fit);
        assert_eq!(receiver.try_iter().count(), fit);
        assert_eq!(receiver.fell_behind().map(|behind| behind.bytes), Some(0));
    }

    #[test]
    fn whoever_writes_is_woken_for_what_waits_already_and_for_each_message_after() {
        let (sender, receiver) = channel();
        let woken = Arc::new(AtomicUsize::new(0));
        sender.send(packet(1)).unwrap();
        let count = Arc::clone(&woken);
        sender.wakes(move || {
            count.fetch_add(1, Ordering::AcqRel);
        });
        assert_eq!(woken.load(Ordering::Acquire), 1, "for the one that waited");
        sender.clone().send(packet(1)).unwrap();
        assert_eq!(woken.load(Ordering::Acquire), 2);
        assert_eq!(receiver.try_iter().count(), 2);
        // A refused one wakes nobody.
        drop(receiver);
        assert!(sender.send(packet(1)).is_err());
        assert_eq!(woken.load(Ordering::Acquire), 2);
        let (_, other) = channel();
        assert!(!sender.feeds(&other));
    }

    #[test]
    fn a_gone_stream_refuses_and_counts_nothing() {
        let (sender, receiver) = channel();
        let waiting = Arc::clone(&receiver.waiting);
        drop(receiver);
        assert!(sender.send(packet(10)).is_err());
        assert_eq!(waiting.messages.load(Ordering::Acquire), 0);
        assert_eq!(waiting.bytes.load(Ordering::Acquire), 0);
    }
}
