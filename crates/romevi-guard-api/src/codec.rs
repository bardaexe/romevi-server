// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: MIT

//! Writing and reading the records' bytes: little-endian numbers and fixed fields, and one last
//! field that takes what is left.

/// Why a record was not read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Malformed {
    /// Another schema than the one this crate knows: its number.
    Schema(u16),
    /// Cut short, too long, or with a value the schema does not have.
    Form,
}

impl std::fmt::Display for Malformed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Malformed::Schema(found) => write!(f, "a record of schema {found}"),
            Malformed::Form => f.write_str("a record that does not read"),
        }
    }
}

impl std::error::Error for Malformed {}

#[derive(Default)]
pub(crate) struct Writer(Vec<u8>);

impl Writer {
    pub(crate) fn u8(&mut self, value: u8) -> &mut Self {
        self.bytes(&[value])
    }

    pub(crate) fn u16(&mut self, value: u16) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }

    pub(crate) fn u32(&mut self, value: u32) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }

    pub(crate) fn u64(&mut self, value: u64) -> &mut Self {
        self.bytes(&value.to_le_bytes())
    }

    /// Bytes whose length the reader knows: a fixed field, or all that is left.
    pub(crate) fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        self.0.extend_from_slice(bytes);
        self
    }

    pub(crate) fn finish(self) -> Vec<u8> {
        self.0
    }
}

pub(crate) struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    /// Reads the schema's number, which must be `known`.
    pub(crate) fn schema(&mut self, known: u16) -> Result<(), Malformed> {
        match self.u16()? {
            found if found == known => Ok(()),
            found => Err(Malformed::Schema(found)),
        }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], Malformed> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(Malformed::Form)?;
        self.0 = rest;
        Ok(taken)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Result<[u8; N], Malformed> {
        self.take(N)?.try_into().map_err(|_| Malformed::Form)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, Malformed> {
        self.array().map(u8::from_le_bytes)
    }

    pub(crate) fn u16(&mut self) -> Result<u16, Malformed> {
        self.array().map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self) -> Result<u32, Malformed> {
        self.array().map(u32::from_le_bytes)
    }

    pub(crate) fn u64(&mut self) -> Result<u64, Malformed> {
        self.array().map(u64::from_le_bytes)
    }

    /// 0 or 1.
    pub(crate) fn bool(&mut self) -> Result<bool, Malformed> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Malformed::Form),
        }
    }

    pub(crate) fn f32(&mut self) -> Result<f32, Malformed> {
        self.array().map(f32::from_le_bytes)
    }

    /// Everything left, at most `most` bytes.
    pub(crate) fn rest(&mut self, most: usize) -> Result<Vec<u8>, Malformed> {
        if self.0.len() > most {
            return Err(Malformed::Form);
        }
        self.take(self.0.len()).map(<[u8]>::to_vec)
    }

    /// The record ends here.
    pub(crate) fn end(&self) -> Result<(), Malformed> {
        self.0.is_empty().then_some(()).ok_or(Malformed::Form)
    }
}

/// A value that travels as a field of a record.
pub(crate) trait Field: Sized {
    fn write(&self, out: &mut Writer);
    fn read(read: &mut Reader) -> Result<Self, Malformed>;
}

macro_rules! number_fields {
    ($($type:ident),+) => {$(
        impl Field for $type {
            fn write(&self, out: &mut Writer) {
                out.bytes(&self.to_le_bytes());
            }
            fn read(read: &mut Reader) -> Result<Self, Malformed> {
                read.$type()
            }
        }
    )+};
}

number_fields!(u16, u32, u64, f32);

impl Field for bool {
    fn write(&self, out: &mut Writer) {
        out.u8((*self).into());
    }
    fn read(read: &mut Reader) -> Result<Self, Malformed> {
        read.bool()
    }
}

impl Field for [f32; 3] {
    fn write(&self, out: &mut Writer) {
        self.iter().for_each(|axis| axis.write(out));
    }
    fn read(read: &mut Reader) -> Result<Self, Malformed> {
        Ok([read.f32()?, read.f32()?, read.f32()?])
    }
}

impl<T: Field> Field for Option<T> {
    fn write(&self, out: &mut Writer) {
        self.is_some().write(out);
        if let Some(value) = self {
            value.write(out);
        }
    }
    fn read(read: &mut Reader) -> Result<Self, Malformed> {
        read.bool()?.then(|| T::read(read)).transpose()
    }
}

/// Bytes take all that is left: only a record's last field may be this.
impl Field for Vec<u8> {
    fn write(&self, out: &mut Writer) {
        out.bytes(self);
    }
    fn read(read: &mut Reader) -> Result<Self, Malformed> {
        read.rest(crate::RECORD_MAX)
    }
}
