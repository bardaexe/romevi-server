// Copyright (c) 2026 ROME VI and the ROME VI contributors.
// SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

use crate::VoiceError;
use std::{io::Write, path::Path};

pub fn write_wave(path: &Path, samples: &[i16]) -> Result<(), VoiceError> {
    let length = u32::try_from(samples.len().checked_mul(2).ok_or(VoiceError::Frame)?)
        .map_err(|_| VoiceError::Frame)?;
    if length > 48000 * 2 * 30 {
        return Err(VoiceError::Frame);
    }
    let mut file = std::fs::File::create(path)?;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + length).to_le_bytes())?;
    file.write_all(b"WAVEfmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&48000u32.to_le_bytes())?;
    file.write_all(&96000u32.to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&length.to_le_bytes())?;
    for sample in samples {
        file.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}

pub fn read_wave(path: &Path) -> Result<Vec<i16>, VoiceError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(3_000_001)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 3_000_000
        || bytes.get(..4) != Some(b"RIFF")
        || bytes.get(8..12) != Some(b"WAVE")
    {
        return Err(VoiceError::Frame);
    }
    let mut offset = 12usize;
    let mut valid = false;
    let mut audio = None;
    while let Some(header) = bytes.get(offset..offset + 8) {
        let size = usize::try_from(u32::from_le_bytes(
            header[4..8].try_into().map_err(|_| VoiceError::Frame)?,
        ))
        .map_err(|_| VoiceError::Frame)?;
        let begin = offset + 8;
        let end = begin.checked_add(size).ok_or(VoiceError::Frame)?;
        let data = bytes.get(begin..end).ok_or(VoiceError::Frame)?;
        match &header[..4] {
            b"fmt " => {
                valid = data.len() >= 16
                    && data[..2] == 1u16.to_le_bytes()
                    && data[2..4] == 1u16.to_le_bytes()
                    && data[4..8] == 48000u32.to_le_bytes()
                    && data[14..16] == 16u16.to_le_bytes();
            }
            b"data" => audio = Some(data),
            _ => {}
        }
        offset = end.checked_add(size % 2).ok_or(VoiceError::Frame)?;
    }
    let audio = audio
        .filter(|a| valid && a.len() % 2 == 0)
        .ok_or(VoiceError::Frame)?;
    Ok(audio
        .chunks_exact(2)
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect())
}
