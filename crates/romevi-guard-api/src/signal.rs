// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! What is said about a player: by the anti-cheat library, or by something a server owner chose
//! to listen to. The code says nothing to a server; its category and level are what an owner and
//! their resources work with.

use crate::codec::{Field, Malformed, Reader, Writer};

/// The record's schema.
pub(crate) const SCHEMA: u16 = 1;
/// The longest context, in bytes.
pub const CONTEXT_MAX: usize = 64;
/// Codes from here up are a server's own resources'.
pub const RESOURCE_CODES: u32 = 0x8000_0000;

/// Declares an enum that travels as a number, its variants' numbers fixed.
macro_rules! wire_enum {
    ($(#[$about:meta])* $name:ident { $($(#[$each:meta])* $variant:ident = $number:literal,)+ }) => {
        $(#[$about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u8)]
        pub enum $name { $($(#[$each])* $variant = $number,)+ }

        impl $name {
            /// Every one, in the order of their numbers.
            pub const ALL: &[Self] = &[$(Self::$variant),+];
        }

        impl $crate::codec::Field for $name {
            fn write(&self, out: &mut $crate::codec::Writer) {
                out.u8(*self as u8);
            }
            fn read(read: &mut $crate::codec::Reader) -> Result<Self, $crate::Malformed> {
                match read.u8()? {
                    $($number => Ok(Self::$variant),)+
                    _ => Err($crate::Malformed::Form),
                }
            }
        }
    };
}
pub(crate) use wire_enum;

wire_enum! {
    /// Who said it.
    Source {
        /// One of the server's own rules.
        ServerRule = 0,
        /// The anti-cheat library beside the server.
        ServerDetector = 1,
        /// The player's PC.
        Client = 2,
        /// The player's launcher.
        Launcher = 3,
        /// A resource of the server.
        Resource = 4,
        /// An admin of the server.
        Admin = 5,
        /// The ROME VI portal.
        Portal = 6,
    }
}

wire_enum! {
    /// What it is about, as coarsely as an owner is told.
    Category {
        Movement = 0,
        Combat = 1,
        Entity = 2,
        Economy = 3,
        Protocol = 4,
        Integrity = 5,
        Environment = 6,
        Resource = 7,
    }
}

wire_enum! {
    /// How sure its source is, the least first.
    Level {
        Note = 0,
        Suspicion = 1,
        Strong = 2,
        Proof = 3,
    }
}

/// Where the record behind a signal is kept, and how to know it is the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvidenceRef {
    pub id: [u8; 16],
    pub sha256: [u8; 32],
    /// In bytes.
    pub size: u32,
}

/// One statement about one player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    /// Its own: a repeat is the same statement again.
    pub id: [u8; 16],
    pub source: Source,
    /// Opaque; from [`RESOURCE_CODES`] up, a resource's.
    pub code: u32,
    pub category: Category,
    pub level: Level,
    /// The player's profile id on this server.
    pub account: u64,
    /// The player's seat id, and which connection of that seat it was.
    pub seat: u64,
    pub connection: u32,
    /// Unix milliseconds.
    pub at: u64,
    /// The server's clock, in milliseconds.
    pub server_at: u32,
    /// How many events it sums up, and over how many milliseconds.
    pub count: u32,
    pub window_ms: u32,
    /// The server had already refused what it is about, so nobody else was affected.
    pub prevented: bool,
    pub evidence: Option<EvidenceRef>,
    /// Which version of its source, and of that one's configuration, said it.
    pub detector_version: u32,
    pub config_version: u32,
    /// At most [`CONTEXT_MAX`] bytes.
    pub context: Vec<u8>,
}

impl Signal {
    /// The record's bytes; none when the context is longer than [`CONTEXT_MAX`].
    pub fn encode(&self) -> Option<Vec<u8>> {
        if self.context.len() > CONTEXT_MAX {
            return None;
        }
        let mut out = Writer::default();
        out.u16(SCHEMA)
            .bytes(&self.id)
            .u8(self.source as u8)
            .u32(self.code)
            .u8(self.category as u8)
            .u8(self.level as u8)
            .u64(self.account)
            .u64(self.seat)
            .u32(self.connection)
            .u64(self.at)
            .u32(self.server_at)
            .u32(self.count)
            .u32(self.window_ms)
            .u8(self.prevented.into())
            .u8(self.evidence.is_some().into());
        if let Some(evidence) = &self.evidence {
            out.bytes(&evidence.id)
                .bytes(&evidence.sha256)
                .u32(evidence.size);
        }
        out.u32(self.detector_version)
            .u32(self.config_version)
            .bytes(&self.context);
        Some(out.finish())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut read = Reader::new(bytes);
        read.schema(SCHEMA)?;
        // The fields are read in the order they are written here.
        Ok(Self {
            id: read.array()?,
            source: Source::read(&mut read)?,
            code: read.u32()?,
            category: Category::read(&mut read)?,
            level: Level::read(&mut read)?,
            account: read.u64()?,
            seat: read.u64()?,
            connection: read.u32()?,
            at: read.u64()?,
            server_at: read.u32()?,
            count: read.u32()?,
            window_ms: read.u32()?,
            prevented: read.bool()?,
            evidence: evidence(&mut read)?,
            detector_version: read.u32()?,
            config_version: read.u32()?,
            context: read.rest(CONTEXT_MAX)?,
        })
    }
}

fn evidence(read: &mut Reader) -> Result<Option<EvidenceRef>, Malformed> {
    if !read.bool()? {
        return Ok(None);
    }
    Ok(Some(EvidenceRef {
        id: read.array()?,
        sha256: read.array()?,
        size: read.u32()?,
    }))
}

/// One with every field set, for the tests.
#[cfg(test)]
pub(crate) fn sample() -> Signal {
    Signal {
        id: [3; 16],
        source: Source::Resource,
        code: RESOURCE_CODES + 5,
        category: Category::Resource,
        level: Level::Note,
        account: 11,
        seat: 22,
        connection: 33,
        at: 44,
        server_at: 55,
        count: 66,
        window_ms: 77,
        prevented: true,
        evidence: Some(EvidenceRef {
            id: [8; 16],
            sha256: [9; 32],
            size: 10,
        }),
        detector_version: 88,
        config_version: 99,
        context: vec![1, 2, 3],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_comes_back_as_it_went() {
        for &source in Source::ALL {
            for &category in Category::ALL {
                for &level in Level::ALL {
                    let sent = Signal {
                        source,
                        category,
                        level,
                        ..sample()
                    };
                    assert_eq!(Signal::decode(&sent.encode().unwrap()), Ok(sent));
                }
            }
        }
        let bare = Signal {
            evidence: None,
            prevented: false,
            context: Vec::new(),
            ..sample()
        };
        assert_eq!(Signal::decode(&bare.encode().unwrap()), Ok(bare));
    }

    #[test]
    fn a_cut_a_long_or_an_unknown_one_is_refused() {
        let whole = Signal {
            context: Vec::new(),
            ..sample()
        };
        let bytes = whole.encode().unwrap();
        for cut in 0..bytes.len() {
            assert_eq!(Signal::decode(&bytes[..cut]), Err(Malformed::Form), "{cut}");
        }
        let long = Signal {
            context: vec![0; CONTEXT_MAX + 1],
            ..whole
        };
        assert_eq!(long.encode(), None);
        let mut padded = bytes.clone();
        padded.extend([0; CONTEXT_MAX + 1]);
        assert_eq!(Signal::decode(&padded), Err(Malformed::Form));
        let mut newer = bytes.clone();
        newer[..2].copy_from_slice(&7u16.to_le_bytes());
        assert_eq!(Signal::decode(&newer), Err(Malformed::Schema(7)));
        // The source, right after the schema and the id.
        let mut unknown = bytes;
        unknown[2 + 16] = 200;
        assert_eq!(Signal::decode(&unknown), Err(Malformed::Form));
    }
}
