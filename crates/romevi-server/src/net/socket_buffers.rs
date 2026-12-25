// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! What the start says of the UDP socket's buffers: the room the system gave it, and a warning
//! with what to change when that is less than the socket asked for. A busy server with too
//! little room drops packets without a word (players see rubber-banding and lag).
use romevi_quic::SocketBuffers;

/// Bytes in a KiB, for the sizes the log shows.
const KIB: usize = 1024;

/// Logs the buffers at start: a line of what was given, and a warning when either is short.
pub(crate) fn report(buffers: Option<SocketBuffers>) {
    let Some(buffers) = buffers else {
        return;
    };
    info!("server", "{}", summary(&buffers));
    if let Some(warning) = warning(&buffers, cfg!(target_os = "linux")) {
        warn!("server", "{warning}");
    }
}

/// `UDP buffers: receive 2048 KiB, send 2048 KiB (asked 2048 KiB)`.
fn summary(buffers: &SocketBuffers) -> String {
    format!(
        "UDP buffers: receive {}, send {} (asked {})",
        size(buffers.receive),
        size(buffers.send),
        size(Some(buffers.asked))
    )
}

/// The warning for buffers smaller than asked, with the commands that raise Linux's limits
/// when `linux`; none when both are as asked.
fn warning(buffers: &SocketBuffers, linux: bool) -> Option<String> {
    if !buffers.short() {
        return None;
    }
    let mut text = format!(
        "the system gave the UDP socket less room than the {} it asked for (receive {}, send \
         {}): a busy server may drop packets",
        size(Some(buffers.asked)),
        size(buffers.receive),
        size(buffers.send)
    );
    if linux {
        let asked = buffers.asked;
        text.push_str(&format!(
            "; raise the limits with `sudo sysctl -w net.core.rmem_max={asked} \
             net.core.wmem_max={asked}` and keep them in /etc/sysctl.d, then restart the server"
        ));
    }
    Some(text)
}

/// A size in KiB, or `unknown` when the system would not say.
fn size(bytes: Option<usize>) -> String {
    match bytes {
        Some(bytes) => format!("{} KiB", bytes / KIB),
        None => "unknown".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use romevi_quic::ASKED_BUFFER;

    /// Linux's default cap (`net.core.rmem_max`), in bytes.
    const LINUX_DEFAULT: usize = 212_992;

    fn buffers(receive: Option<usize>, send: Option<usize>) -> SocketBuffers {
        SocketBuffers {
            asked: ASKED_BUFFER,
            receive,
            send,
        }
    }

    #[test]
    fn buffers_as_asked_bring_no_warning() {
        let granted = buffers(Some(ASKED_BUFFER), Some(ASKED_BUFFER));
        assert_eq!(warning(&granted, true), None);
        assert_eq!(
            summary(&granted),
            "UDP buffers: receive 2048 KiB, send 2048 KiB (asked 2048 KiB)"
        );
    }

    #[test]
    fn short_buffers_on_linux_name_the_sysctl_to_raise() {
        let capped = buffers(Some(LINUX_DEFAULT), Some(LINUX_DEFAULT));
        let text = warning(&capped, true).unwrap();
        assert!(text.contains("receive 208 KiB, send 208 KiB"), "{text}");
        assert!(
            text.contains("net.core.rmem_max=2097152 net.core.wmem_max=2097152"),
            "{text}"
        );
    }

    #[test]
    fn short_buffers_elsewhere_warn_without_a_sysctl() {
        let small = buffers(Some(ASKED_BUFFER), None);
        assert_eq!(warning(&small, false), None);
        let text = warning(&buffers(None, Some(LINUX_DEFAULT)), false).unwrap();
        assert!(text.contains("receive unknown, send 208 KiB"), "{text}");
        assert!(!text.contains("sysctl"), "{text}");
    }
}
