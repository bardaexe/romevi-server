//! One-shot lobby discovery uses the guest credential without occupying a seat.
//! The server checks the request in `darner-session-server`.

use std::net::{SocketAddr, TcpStream};

use crate::{CONNECT_TIMEOUT, Error, Snapshot, VERSION, Wire, parse_snapshot, validate_key};

/// Read the lobby roster without joining or changing its revision.
///
/// # Errors
/// Returns an error when the server is unreachable, the guest key is rejected,
/// or the peer uses an incompatible protocol.
pub fn inspect(address: SocketAddr, key: &str) -> Result<Snapshot, Error> {
    validate_key(key)?;
    let mut wire = Wire::new(TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)?)?;
    let key = if key.is_empty() { "-" } else { key };
    wire.write(&format!("INSPECT {VERSION} {key}"))?;
    parse_snapshot(&wire.read()?)
}
