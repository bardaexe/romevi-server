// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! A vehicle's number plate text (protocol 28): what the server holds of it in the vehicle's
//! detail ([`crate::entity::VehicleDetail::plate`]), set by a resource or read back from the
//! game that simulates the car (`ToServer::Plate`), and put on every game's copy.
//!
//! The game keeps a plate's text as 8 bytes, padded with NULs (`docs/design/NATIVES-TRACED.md`,
//! "Plate text"). One rule decides what a plate is: 1 to [`MAX_PLATE`] bytes, each printable
//! ASCII (`0x20..=0x7E`), and no lower-case letter (the script API upper-cases a text before it
//! asks). Spaces may be anywhere: eight spaces is a blank plate.

use crate::Error;

/// The most bytes a plate's text has: the game keeps 8.
pub const MAX_PLATE: usize = 8;

/// A plate's text: its bytes, then NUL padding to [`MAX_PLATE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Plate([u8; MAX_PLATE]);

impl Plate {
    /// The plate whose text is `text`, when it is one (the rule above).
    pub fn new(text: &str) -> Result<Self, Error> {
        let bytes = text.as_bytes();
        let one = (1..=MAX_PLATE).contains(&bytes.len())
            && bytes
                .iter()
                .all(|byte| (b' '..=b'~').contains(byte) && !byte.is_ascii_lowercase());
        if !one {
            return Err(Error::BadFrame);
        }
        let mut plate = [0u8; MAX_PLATE];
        plate[..bytes.len()].copy_from_slice(bytes);
        Ok(Self(plate))
    }

    /// The plate held in the game's 8 bytes: the text up to the first NUL, when it is one.
    pub fn from_bytes(bytes: [u8; MAX_PLATE]) -> Result<Self, Error> {
        let length = bytes
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(MAX_PLATE);
        let text = std::str::from_utf8(&bytes[..length]).map_err(|_| Error::BadFrame)?;
        Self::new(text)
    }

    /// The text, without its padding.
    pub fn as_str(&self) -> &str {
        let length = self.len();
        // Only printable ASCII is ever stored (`new`).
        std::str::from_utf8(&self.0[..length]).unwrap_or_default()
    }

    /// The text's bytes, without its padding.
    pub fn len(&self) -> usize {
        self.0
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(MAX_PLATE)
    }

    /// Never true: a plate has at least one byte.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The 8 bytes as the game keeps them: the text, then NULs.
    pub fn bytes(&self) -> [u8; MAX_PLATE] {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plate_is_one_to_eight_printable_bytes_without_lower_case() {
        for good in [
            "A", "ROME VI", "12345678", "AB-12", "        ", " X ", "!@#$%^&*",
        ] {
            let plate = Plate::new(good).unwrap();
            assert_eq!(plate.as_str(), good);
            assert_eq!(plate.len(), good.len());
        }
        for bad in ["", "123456789", "rome", "Ab", "A\tB", "A\0", "É", "~\u{7F}"] {
            assert!(Plate::new(bad).is_err(), "{bad:?}");
        }
        assert_eq!(Plate::new("AB").unwrap().bytes(), *b"AB\0\0\0\0\0\0");
    }

    #[test]
    fn the_game_s_bytes_are_read_up_to_the_first_nul() {
        assert_eq!(
            Plate::from_bytes(*b"12AB\0XYZ").unwrap(),
            Plate::new("12AB").unwrap()
        );
        assert_eq!(
            Plate::from_bytes(*b"87654321").unwrap().as_str(),
            "87654321"
        );
        assert!(Plate::from_bytes([0; MAX_PLATE]).is_err());
        assert!(Plate::from_bytes(*b"ab\0\0\0\0\0\0").is_err());
        assert!(Plate::from_bytes([0xC3, 0xA9, 0, 0, 0, 0, 0, 0]).is_err());
    }
}
