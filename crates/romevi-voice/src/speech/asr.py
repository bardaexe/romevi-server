# Copyright (c) 2026 ROME VI and the ROME VI contributors.
# SPDX-License-Identifier: LicenseRef-ROMEVI-1.0

"""Offline English transcription for the opt-in voice test worker."""
from dataclasses import dataclass
from pathlib import Path
import sys

import soundfile
from scipy.signal import resample_poly
from transformers import WhisperForConditionalGeneration, WhisperProcessor


@dataclass(frozen=True, slots=True)
class SpeechInputError(ValueError):
    reason: str

    def __str__(self) -> str:
        return self.reason


def transcribe(model_path: Path, audio_path: Path) -> str:
    """Decode one bounded mono recording using already-downloaded English weights."""
    samples, rate = soundfile.read(audio_path, dtype="float32")
    if samples.ndim != 1 or rate != 48_000 or not 0 < len(samples) <= 48_000 * 15:
        raise SpeechInputError("Expected at most 15 seconds of mono 48 kHz audio")
    audio = resample_poly(samples, 1, 3)
    processor = WhisperProcessor.from_pretrained(model_path, local_files_only=True)
    model = WhisperForConditionalGeneration.from_pretrained(model_path, local_files_only=True)
    batch = processor(audio, sampling_rate=16_000, return_tensors="pt", return_attention_mask=True)
    generated = model.generate(batch.input_features, attention_mask=batch.attention_mask, max_new_tokens=128)
    return str(processor.batch_decode(generated, skip_special_tokens=True)[0]).strip()


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SpeechInputError("Usage: asr.py LOCAL_MODEL RECORDING.wav")
    print(transcribe(Path(sys.argv[1]), Path(sys.argv[2])))
