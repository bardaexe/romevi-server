// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The room the system gave a UDP socket for datagrams waiting to be read or sent. The socket
//! asks for [`ASKED_BUFFER`] each way; the system may give less (Linux caps it at
//! `net.core.rmem_max` and `net.core.wmem_max`), and a busy server with too little drops
//! packets without a word. What it gave is read back so the server can say so.

/// The buffer the socket asks for, each way: room for a busy server's bursts and a fast
/// download.
pub const ASKED_BUFFER: usize = 2 * 1024 * 1024;

/// What the system reports of a buffer is double the room it gives on Linux: the kernel counts
/// its own bookkeeping in (socket(7), `SO_RCVBUF`).
const LINUX_REPORTS_DOUBLE: bool = cfg!(any(target_os = "linux", target_os = "android"));

/// The buffers a socket asked for and got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocketBuffers {
    /// The size asked for each way, in bytes.
    pub asked: usize,
    /// The receive buffer the system gave, in bytes; none when it would not say.
    pub receive: Option<usize>,
    /// The send buffer the system gave, in bytes; none when it would not say.
    pub send: Option<usize>,
}

impl SocketBuffers {
    /// The buffers from what the system reported (`reported_double` on Linux, see
    /// [`LINUX_REPORTS_DOUBLE`]).
    pub(crate) fn from_reported(
        asked: usize,
        receive: Option<usize>,
        send: Option<usize>,
        reported_double: bool,
    ) -> Self {
        let given = |reported: usize| match reported_double {
            true => reported / 2,
            false => reported,
        };
        Self {
            asked,
            receive: receive.map(given),
            send: send.map(given),
        }
    }

    /// The buffers of `socket`, read back after asking.
    pub(crate) fn read(state: &quinn_udp::UdpSocketState, socket: &std::net::UdpSocket) -> Self {
        Self::from_reported(
            ASKED_BUFFER,
            state.recv_buffer_size(socket.into()).ok(),
            state.send_buffer_size(socket.into()).ok(),
            LINUX_REPORTS_DOUBLE,
        )
    }

    /// Either buffer is smaller than asked (one the system would not report is not counted).
    pub fn short(&self) -> bool {
        [self.receive, self.send]
            .into_iter()
            .flatten()
            .any(|given| given < self.asked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Linux's default cap on both buffers (`net.core.rmem_max`), as getsockopt reports it.
    const LINUX_DEFAULT_REPORTED: usize = 2 * 212_992;

    #[test]
    fn linux_reports_double_what_it_gave() {
        let capped = SocketBuffers::from_reported(
            ASKED_BUFFER,
            Some(LINUX_DEFAULT_REPORTED),
            Some(LINUX_DEFAULT_REPORTED),
            true,
        );
        assert_eq!(capped.receive, Some(212_992));
        assert!(capped.short());
        let granted = SocketBuffers::from_reported(
            ASKED_BUFFER,
            Some(2 * ASKED_BUFFER),
            Some(2 * ASKED_BUFFER),
            true,
        );
        assert_eq!(granted.send, Some(ASKED_BUFFER));
        assert!(!granted.short());
    }

    #[test]
    fn other_systems_report_what_they_gave() {
        let granted = SocketBuffers::from_reported(
            ASKED_BUFFER,
            Some(ASKED_BUFFER),
            Some(ASKED_BUFFER),
            false,
        );
        assert!(!granted.short());
        let small_send =
            SocketBuffers::from_reported(ASKED_BUFFER, Some(ASKED_BUFFER), Some(65_536), false);
        assert!(small_send.short());
    }

    #[test]
    fn a_buffer_the_system_will_not_report_is_not_short() {
        let unknown = SocketBuffers::from_reported(ASKED_BUFFER, None, None, false);
        assert!(!unknown.short());
    }

    #[test]
    fn a_real_socket_reports_both_buffers() {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let state = quinn_udp::UdpSocketState::new((&socket).into()).unwrap();
        let buffers = SocketBuffers::read(&state, &socket);
        assert_eq!(buffers.asked, ASKED_BUFFER);
        assert!(buffers.receive.is_some_and(|size| size > 0));
        assert!(buffers.send.is_some_and(|size| size > 0));
    }
}
