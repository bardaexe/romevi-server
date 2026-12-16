// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The server's answer to taking a seat (`JOIN`) or taking it back (`RESUME`).

use crate::validate::check_token;
use crate::{Error, PlayerId, parse_field};

/// The server's answer to `JOIN` or `RESUME`: `JOINED <id> <token>`, or the `ERROR` that
/// refuses the seat.
pub fn parse_joined(frame: &str) -> Result<(PlayerId, String), Error> {
    let mut fields = frame.split_whitespace();
    match fields.next() {
        Some("ERROR") => Err(fields.next().map_or(Error::BadFrame, Error::from_code)),
        Some("JOINED") => {
            let id = PlayerId::new(parse_field(fields.next())?);
            let token = fields.next().ok_or(Error::BadFrame)?;
            check_token(token)?;
            if fields.next().is_some() {
                return Err(Error::BadFrame);
            }
            Ok((id, token.to_owned()))
        }
        _ => Err(Error::BadFrame),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joined_carries_an_opaque_token() {
        let token = "0123456789abcdef0123456789ABCDEF";
        let (id, kept) = parse_joined(&format!("JOINED 7 {token}")).unwrap();
        assert_eq!((id, kept.as_str()), (PlayerId::new(7), token));
        // Whatever word the server picks is sent back as it is.
        let (_, kept) = parse_joined("JOINED 7 some_Token-2").unwrap();
        assert_eq!(kept, "some_Token-2");
        for bad in [
            "JOINED 7".to_string(),
            "JOINED 7 a/b".to_string(),
            format!("JOINED 7 {}", "a".repeat(65)),
            format!("JOINED 7 {token} extra"),
            "JOINED x token".to_string(),
            "WELCOME 7 token".to_string(),
            String::new(),
        ] {
            assert!(matches!(parse_joined(&bad), Err(Error::BadFrame)), "{bad}");
        }
        assert!(matches!(parse_joined("ERROR full"), Err(Error::Full)));
        assert!(matches!(
            parse_joined("ERROR host-present"),
            Err(Error::BadFrame)
        ));
        assert!(matches!(parse_joined("ERROR"), Err(Error::BadFrame)));
        assert_eq!(PlayerId::new(42).to_string(), "42");
        assert_eq!(PlayerId::new(42).get(), 42);
    }
}
