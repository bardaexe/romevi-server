// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

//! The text of server.cfg and the files it runs, as Windows editors and shells save it: UTF-8
//! with or without a byte order mark (Notepad's "UTF-8 with BOM", PowerShell's
//! `Out-File -Encoding utf8`), or UTF-16 with one (Windows PowerShell's `>` and `>>`). Lines may
//! end in CRLF or LF either way. A file in a code page (Notepad's "ANSI") cannot be told apart
//! from one in another, so it is refused with the line at fault, never read with wrong letters.

/// The byte order mark UTF-8 files may begin with.
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];
/// The byte order mark of a UTF-16 file in little-endian order (Windows' own).
const UTF16_LE_BOM: &[u8] = &[0xFF, 0xFE];
/// The byte order mark of a UTF-16 file in big-endian order.
const UTF16_BE_BOM: &[u8] = &[0xFE, 0xFF];
/// The bytes of one UTF-16 code unit.
const UTF16_UNIT: usize = 2;

/// Why a file's bytes are not text the server reads.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NotText {
    #[error("line {0} is not UTF-8 text: save the file as UTF-8 in your editor")]
    NotUtf8(usize),
    #[error("it is not whole UTF-16 text: save the file as UTF-8 in your editor")]
    BrokenUtf16,
}

/// The text of a config file's `bytes`, without a byte order mark.
pub(crate) fn decode(bytes: &[u8]) -> Result<String, NotText> {
    if let Some(rest) = bytes.strip_prefix(UTF16_LE_BOM) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(UTF16_BE_BOM) {
        return utf16(rest, u16::from_be_bytes);
    }
    let rest = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    match std::str::from_utf8(rest) {
        Ok(text) => Ok(text.to_owned()),
        Err(error) => {
            let before = &rest[..error.valid_up_to()];
            let line = before.iter().filter(|&&byte| byte == b'\n').count() + 1;
            Err(NotText::NotUtf8(line))
        }
    }
}

/// UTF-16 text of `bytes` (after its mark), each unit read with `unit`.
fn utf16(bytes: &[u8], unit: fn([u8; UTF16_UNIT]) -> u16) -> Result<String, NotText> {
    let (pairs, rest) = bytes.as_chunks::<UTF16_UNIT>();
    if !rest.is_empty() {
        return Err(NotText::BrokenUtf16);
    }
    let units: Vec<u16> = pairs.iter().map(|pair| unit(*pair)).collect();
    String::from_utf16(&units).map_err(|_| NotText::BrokenUtf16)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` as UTF-16 with a byte order mark, as Windows PowerShell's `>` writes it.
    fn utf16_le(text: &str) -> Vec<u8> {
        let mut bytes = UTF16_LE_BOM.to_vec();
        bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        bytes
    }

    #[test]
    fn utf8_reads_with_or_without_a_byte_order_mark() {
        let text = "sv_hostname \"Café\"\r\nensure core\r\n";
        assert_eq!(decode(text.as_bytes()).unwrap(), text);
        let marked = [UTF8_BOM, text.as_bytes()].concat();
        assert_eq!(decode(&marked).unwrap(), text);
    }

    #[test]
    fn utf16_reads_in_either_byte_order() {
        let text = "sv_hostname \"Área\"\r\nensure core\r\n";
        assert_eq!(decode(&utf16_le(text)).unwrap(), text);
        let mut big = UTF16_BE_BOM.to_vec();
        big.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(decode(&big).unwrap(), text);
    }

    #[test]
    fn a_code_page_file_is_refused_with_its_line() {
        // "# café" in Windows-1252: é is the single byte 0xE9.
        let ansi = b"ensure core\n# caf\xE9\n";
        assert_eq!(decode(ansi), Err(NotText::NotUtf8(2)));
    }

    #[test]
    fn broken_utf16_is_refused() {
        let mut odd = utf16_le("ensure core");
        odd.push(b'x');
        assert_eq!(decode(&odd), Err(NotText::BrokenUtf16));
        // A lone high surrogate.
        let lone = [UTF16_LE_BOM, &[0x00, 0xD8]].concat();
        assert_eq!(decode(&lone), Err(NotText::BrokenUtf16));
    }
}
