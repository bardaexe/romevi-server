// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! One QUIC connection as blocking handles: streams, datagrams, close codes.

use std::{
    fmt, io,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use bytes::Bytes;
use quinn_proto::{ConnectionError, Dir, SendDatagramError, TransportErrorCode, VarInt};

use crate::{
    endpoint::{Endpoint, Slot},
    stream::Stream,
    trust::Fingerprint,
};

/// The application close codes of ROME VI (QUIC `CONNECTION_CLOSE`, the reason is a short word).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Close {
    /// The player left.
    Left = 0,
    /// Kicked by a moderator.
    Kicked = 1,
    /// Banned.
    Banned = 2,
    /// The story ended the session.
    Story = 3,
    /// The launcher's lease ended.
    Launcher = 4,
    /// The seat was taken back on another connection.
    Replaced = 5,
    /// The server is stopping.
    Stopping = 6,
    /// Too many connections.
    Full = 7,
}

impl Close {
    /// The code on the wire.
    pub const fn code(self) -> u32 {
        self as u32
    }

    /// The close of a code, if it is one of ROME VI's.
    pub const fn from_code(code: u64) -> Option<Self> {
        Some(match code {
            0 => Self::Left,
            1 => Self::Kicked,
            2 => Self::Banned,
            3 => Self::Story,
            4 => Self::Launcher,
            5 => Self::Replaced,
            6 => Self::Stopping,
            7 => Self::Full,
            _ => return None,
        })
    }
}

/// Why a connection ended (or never started).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The peer closed it with an application code (see [`Close`]) and a reason.
    Closed {
        /// The code.
        code: u64,
        /// The reason text.
        reason: String,
    },
    /// This side closed it.
    Local {
        /// The code.
        code: u64,
        /// The reason text.
        reason: String,
    },
    /// Nothing was heard for the idle timeout, or `connect` gave up.
    TimedOut,
    /// The server's key is not the pinned one, or its signature did not check out.
    Identity,
    /// No common ALPN: the other side speaks another layout.
    Version,
    /// The server refused the connection (too many connections, or too many from one address).
    Refused,
    /// The peer no longer knows the connection (it restarted).
    Reset,
    /// [`Trust::Loopback`](crate::Trust::Loopback) with a non-loopback address; nothing was sent.
    NotLoopback,
    /// The endpoint stopped or was closed.
    Stopped,
    /// A protocol or local error.
    Transport(String),
}

impl Reason {
    /// The ROME VI close this reason carries: the peer's code, or [`Close::Full`] for a refusal.
    pub fn close(&self) -> Option<Close> {
        match self {
            Self::Closed { code, .. } => Close::from_code(*code),
            Self::Refused => Some(Close::Full),
            _ => None,
        }
    }

    /// The `io::ErrorKind` this reason reads as: `TimedOut` for silence, `ConnectionRefused`
    /// for a refusal, `ConnectionReset` for everything that ends a live connection.
    pub fn kind(&self) -> io::ErrorKind {
        match self {
            Self::TimedOut => io::ErrorKind::TimedOut,
            Self::Refused => io::ErrorKind::ConnectionRefused,
            Self::NotLoopback => io::ErrorKind::InvalidInput,
            Self::Identity | Self::Version => io::ErrorKind::InvalidData,
            _ => io::ErrorKind::ConnectionReset,
        }
    }

    /// The reason inside an `io::Error` returned by this crate, if there is one.
    pub fn of(error: &io::Error) -> Option<&Reason> {
        error.get_ref()?.downcast_ref::<Reason>()
    }

    pub(crate) fn from_quic(error: ConnectionError, refused_identity: bool) -> Self {
        const NO_APPLICATION_PROTOCOL: u8 = 120;
        if refused_identity {
            return Self::Identity;
        }
        match error {
            ConnectionError::VersionMismatch => Self::Version,
            ConnectionError::TransportError(error) => {
                if error.code == TransportErrorCode::crypto(NO_APPLICATION_PROTOCOL) {
                    Self::Version
                } else {
                    Self::Transport(error.to_string())
                }
            }
            ConnectionError::ConnectionClosed(close) => {
                if close.error_code == TransportErrorCode::CONNECTION_REFUSED {
                    Self::Refused
                } else if close.error_code == TransportErrorCode::crypto(NO_APPLICATION_PROTOCOL) {
                    Self::Version
                } else {
                    Self::Transport(close.to_string())
                }
            }
            ConnectionError::ApplicationClosed(close) => Self::Closed {
                code: close.error_code.into_inner(),
                reason: String::from_utf8_lossy(&close.reason).into_owned(),
            },
            ConnectionError::Reset => Self::Reset,
            ConnectionError::TimedOut => Self::TimedOut,
            ConnectionError::LocallyClosed => Self::Local {
                code: 0,
                reason: String::new(),
            },
            ConnectionError::CidsExhausted => Self::Transport(error.to_string()),
        }
    }
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed { code, reason } => write!(f, "closed by the peer ({code} {reason})"),
            Self::Local { code, reason } => write!(f, "closed ({code} {reason})"),
            Self::TimedOut => f.write_str("timed out"),
            Self::Identity => f.write_str("the server's identity does not match"),
            Self::Version => f.write_str("no common application protocol"),
            Self::Refused => f.write_str("refused by the server"),
            Self::Reset => f.write_str("reset by the peer"),
            Self::NotLoopback => {
                f.write_str("an unverified connection must be to a loopback address")
            }
            Self::Stopped => f.write_str("the endpoint stopped"),
            Self::Transport(text) => write!(f, "transport error: {text}"),
        }
    }
}

impl std::error::Error for Reason {}

impl From<Reason> for io::Error {
    fn from(reason: Reason) -> Self {
        io::Error::new(reason.kind(), reason)
    }
}

/// A QUIC connection. Clones share it; when the last clone (and every [`Stream`] of it) is
/// dropped, the connection is closed with code 0.
#[derive(Clone)]
pub struct Connection(pub(crate) Arc<Handle>);

pub(crate) struct Handle {
    pub(crate) endpoint: Endpoint,
    pub(crate) slot: Arc<Slot>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.endpoint.release(self.slot.clone());
    }
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection")
            .field("handle", &self.0.slot.handle)
            .field("closed", &self.0.slot.closed.get())
            .finish()
    }
}

impl Connection {
    pub(crate) fn slot(&self) -> &Arc<Slot> {
        &self.0.slot
    }

    /// The endpoint the connection runs on (its socket): to [`Endpoint::rebind`] it, say.
    pub fn endpoint(&self) -> &Endpoint {
        &self.0.endpoint
    }

    /// A number that names this connection among every other of the process, for the
    /// application's own maps (clones share it).
    pub fn id(&self) -> u64 {
        self.0.slot.id
    }

    /// Opens a bidirectional stream, waiting while the peer's stream limit is reached. The peer
    /// sees the stream when the first byte is written.
    pub fn open_bi(&self, deadline: Option<Instant>) -> io::Result<Stream> {
        let id = self
            .endpoint()
            .wait(self.slot(), deadline, |state, handle| {
                let entry = state.entry(handle)?;
                Ok(entry.conn.streams().open(Dir::Bi))
            })?;
        Ok(Stream::new(self.clone(), id))
    }

    /// Takes the next stream the peer opened, waiting for one.
    pub fn accept_bi(&self, deadline: Option<Instant>) -> io::Result<Stream> {
        let id = self
            .endpoint()
            .wait(self.slot(), deadline, |state, handle| {
                Ok(state.entry(handle)?.incoming.pop_front())
            })?;
        Ok(Stream::new(self.clone(), id))
    }

    /// Queues an unreliable datagram. If the send buffer is full the oldest waiting datagrams
    /// are dropped, so stale state never queues.
    pub fn send_datagram(&self, data: &[u8]) -> io::Result<()> {
        let data = Bytes::copy_from_slice(data);
        self.endpoint().wait(self.slot(), None, |state, handle| {
            let entry = state.entry(handle)?;
            if let Some(reason) = handle.closed.get() {
                return Err(reason.clone().into());
            }
            match entry.conn.datagrams().send(data.clone(), true) {
                Ok(()) => {
                    state.touch(handle.handle);
                    Ok(Some(()))
                }
                Err(SendDatagramError::Blocked(_)) => Ok(None),
                Err(error) => Err(io::Error::new(io::ErrorKind::InvalidInput, error)),
            }
        })
    }

    /// The next received datagram, waiting for one.
    pub fn recv_datagram(&self, deadline: Option<Instant>) -> io::Result<Bytes> {
        self.endpoint()
            .wait(self.slot(), deadline, |state, handle| {
                Ok(state.entry(handle)?.conn.datagrams().recv())
            })
    }

    /// The next received datagram if one is waiting.
    pub fn try_recv_datagram(&self) -> io::Result<Option<Bytes>> {
        match self.recv_datagram(Some(Instant::now())) {
            Ok(data) => Ok(Some(data)),
            Err(error)
                if error.kind() == io::ErrorKind::TimedOut && Reason::of(&error).is_none() =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// The largest datagram that may be sent now, or `None` if the peer takes none.
    pub fn max_datagram_size(&self) -> Option<usize> {
        self.endpoint()
            .peek(self.slot(), |entry| entry.conn.datagrams().max_size())
            .flatten()
    }

    /// Closes the connection with a code and a short reason. Data not yet sent is discarded;
    /// to deliver a last answer first, [`Stream::finish`] and [`Stream::wait_finished`].
    pub fn close(&self, code: u32, reason: &str) {
        self.endpoint().close_connection(
            self.slot(),
            VarInt::from_u32(code),
            reason,
            Reason::Local {
                code: u64::from(code),
                reason: reason.to_owned(),
            },
        );
    }

    /// The server knows who is on this connection now (its peer proved an account): from now
    /// on it no longer counts toward the limit of connections open at once from its address
    /// ([`crate::Limits::connections_per_ip`]), so any number of known peers can share one
    /// address. Its handshake still counts toward the address's handshakes in their window.
    /// Calling it again does nothing; neither does it on a client's connection.
    pub fn vouch(&self) {
        self.endpoint().vouch(self.slot());
    }

    /// Why the connection ended, once it has.
    pub fn closed(&self) -> Option<Reason> {
        self.slot().closed.get().cloned()
    }

    /// Waits until the connection ends or the deadline passes; why it ended, if it did.
    pub fn wait_closed(&self, deadline: Option<Instant>) -> Option<Reason> {
        let _ = self
            .endpoint()
            .wait::<()>(self.slot(), deadline, |_, _| Ok(None));
        self.closed()
    }

    /// The server's key as verified in the handshake (client side), if the handshake finished.
    pub fn server_key(&self) -> Option<Fingerprint> {
        self.slot().key.get().copied()
    }

    /// The peer's address now (it changes when the peer migrates).
    pub fn remote_address(&self) -> Option<SocketAddr> {
        self.endpoint()
            .peek(self.slot(), |entry| entry.conn.remote_address())
    }

    /// The relay this connection's packets last came through (none: they come directly).
    #[cfg(feature = "server")]
    pub fn via(&self) -> Option<SocketAddr> {
        self.endpoint().via(self.slot())
    }

    /// The current round-trip estimate.
    pub fn rtt(&self) -> Option<Duration> {
        self.endpoint().peek(self.slot(), |entry| entry.conn.rtt())
    }
}
