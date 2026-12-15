"""The matrix of test files: what is generated with ffmpeg, and how the groups are described."""

from __future__ import annotations

import cases_lossless
import cases_lossy
import cases_other
import cases_pcm
from model import Case, Group, lavfi_source

__all__ = ["Case", "Group", "build_groups", "lavfi_source"]

DAMAGED_SOURCES = {
    "wav": ("wav-pcm/pcm_s16le_2ch_44100.wav", 2, 44100),
    "aiff": ("aiff-pcm/pcm_s16be_2ch_22050.aiff", 2, 22050),
    "caf": ("caf-pcm/pcm_s16le_2ch_44100.caf", 2, 44100),
    "flac": ("flac/flac_2ch_16bit_44100_cl5.flac", 2, 44100),
    "mp3": ("mp3/mp3_cbr128_2ch_44100.mp3", 2, 44100),
    "aac": ("aac/aac_lc_2ch_44100.aac", 2, 44100),
    "m4a": ("aac/aac_lc_2ch_44100_cbr96.m4a", 2, 44100),
    "alac": ("alac/alac_2ch_16bit_44100.m4a", 2, 44100),
    "vorbis": ("vorbis/vorbis_2ch_44100_q3.ogg", 2, 44100),
    "opus": ("opus/opus_2ch_48000_96k.opus", 2, 48000),
    "mkv": ("flac/flac_2ch_16bit_44100.mkv", 2, 44100),
}


def build_groups() -> list[Group]:
    groups = [*cases_pcm.groups(), *cases_lossless.groups(), *cases_lossy.groups()]
    groups.extend(cases_other.groups())
    groups.append(cases_other.damaged(DAMAGED_SOURCES))
    return groups
