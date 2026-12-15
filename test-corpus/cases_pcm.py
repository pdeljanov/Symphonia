"""PCM and ADPCM, in the containers that carry them."""

from __future__ import annotations

from model import STRESS_SOURCES, TAGS, Case, Group, case

SHORT = 0.25
RATES = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 192000]
CHANNELS = [3, 4, 5, 6, 7, 8]


def _duration(ch: int, rate: int, bytes_per_sample: int) -> float:
    """Keeps files at about 100 KB or less."""
    return min(1.0, max(0.02, 100_000 / (ch * rate * bytes_per_sample)))


def _codec_matrix(key: str, ext: str, codecs: dict[str, int], combos: list[tuple[int, int]],
                  extra: tuple[str, ...] = ()) -> list[Case]:
    cases = []
    for codec, width in codecs.items():
        for ch, rate in combos:
            cases.append(case(key, f"{codec}_{ch}ch_{rate}.{ext}", ch, rate, "-c:a", codec, *extra,
                              duration=_duration(ch, rate, width)))
    return cases


def _channel_and_rate_sweeps(key: str, ext: str, codec: str, width: int, extra: tuple[str, ...] = ()) -> list[Case]:
    cases = [case(key, f"{codec}_{ch}ch_48000.{ext}", ch, 48000, "-c:a", codec, *extra,
                  duration=_duration(ch, 48000, width)) for ch in CHANNELS]
    cases += [case(key, f"{codec}_2ch_{rate}.{ext}", 2, rate, "-c:a", codec, *extra,
                   duration=_duration(2, rate, width)) for rate in RATES]
    return cases


def wav() -> Group:
    codecs = {"pcm_u8": 1, "pcm_s16le": 2, "pcm_s24le": 3, "pcm_s32le": 4, "pcm_f32le": 4, "pcm_f64le": 8,
              "pcm_alaw": 1, "pcm_mulaw": 1}
    combos = [(1, 8000), (1, 44100), (2, 11025), (2, 22050), (2, 44100), (2, 48000)]
    cases = _codec_matrix("wav-pcm", "wav", codecs, combos)
    for codec, width in (("pcm_s16le", 2), ("pcm_s24le", 3), ("pcm_f32le", 4)):
        cases += _channel_and_rate_sweeps("wav-pcm", "wav", codec, width)[: len(CHANNELS)]
    cases += _channel_and_rate_sweeps("wav-pcm", "wav", "pcm_s16le", 2)[len(CHANNELS):]
    cases += _channel_and_rate_sweeps("wav-pcm", "wav", "pcm_s24le", 3)[len(CHANNELS):][-3:]
    for source in STRESS_SOURCES:
        cases.append(case("wav-pcm", f"pcm_s16le_2ch_22050_{source}.wav", 2, 22050, "-c:a", "pcm_s16le",
                          source=source, duration=SHORT))
    cases += [
        case("wav-pcm", "pcm_f32le_2ch_22050_clip.wav", 2, 22050, "-c:a", "pcm_f32le", source="clip", duration=SHORT),
        case("wav-pcm", "pcm_s16le_2ch_44100_tags.wav", 2, 44100, "-c:a", "pcm_s16le", *TAGS, duration=SHORT),
        case("wav-pcm", "pcm_s16le_2ch_44100_bext.wav", 2, 44100, "-c:a", "pcm_s16le", "-write_bext", "1",
             "-metadata", "description=Test", "-metadata", "originator=Test", duration=SHORT),
        case("wav-pcm", "pcm_s16le_2ch_44100_peak.wav", 2, 44100, "-c:a", "pcm_s16le", "-write_peak", "on",
             duration=SHORT),
        case("wav-pcm", "pcm_s16le_2ch_44100_no_header_sizes.wav", 2, 44100, "-c:a", "pcm_s16le", "-write_bext", "1",
             "-flags", "+bitexact", duration=SHORT),
        case("wav-pcm", "pcm_s16le_2ch_44100_rf64.wav", 2, 44100, "-c:a", "pcm_s16le", "-rf64", "always",
             duration=SHORT, note="RF64"),
        case("wav-pcm", "pcm_s24le_6ch_48000_rf64.wav", 6, 48000, "-c:a", "pcm_s24le", "-rf64", "always",
             duration=0.1, note="RF64, extensible"),
        case("wav-pcm", "pcm_s16le_1ch_8000_tiny.wav", 1, 8000, "-c:a", "pcm_s16le", duration=0.01),
        case("wav-pcm", "pcm_s16le_1ch_8000_long.wav", 1, 8000, "-c:a", "pcm_s16le", duration=15),
    ]
    return Group("wav-pcm", "WAVE: PCM", "RIFF WAVE with integer, float, A-law and mu-law samples, every channel count and rate, and header variants.", cases)


def wav_compressed() -> Group:
    cases = [
        case("wav-compressed", "mp3_2ch_44100.wav", 2, 44100, "-c:a", "libmp3lame", "-b:a", "128k", "-f", "wav"),
        case("wav-compressed", "mp3_1ch_22050.wav", 1, 22050, "-c:a", "libmp3lame", "-b:a", "64k", "-f", "wav"),
        case("wav-compressed", "mp2_2ch_44100.wav", 2, 44100, "-c:a", "mp2", "-b:a", "192k", "-f", "wav"),
        case("wav-compressed", "ac3_2ch_48000.wav", 2, 48000, "-c:a", "ac3", "-b:a", "192k", "-f", "wav"),
        case("wav-compressed", "ac3_6ch_48000.wav", 6, 48000, "-c:a", "ac3", "-b:a", "448k", "-f", "wav"),
        case("wav-compressed", "dts_2ch_48000.wav", 2, 48000, "-c:a", "dca", "-strict", "-2", "-b:a", "768k",
             "-f", "wav"),
        case("wav-compressed", "aac_2ch_44100.wav", 2, 44100, "-c:a", "aac", "-b:a", "128k", "-f", "wav"),
    ]
    return Group("wav-compressed", "WAVE: compressed formats", "Compressed streams in a RIFF WAVE wrapper.", cases)


def aiff() -> list[Group]:
    cases = _codec_matrix("aiff-pcm", "aiff", {"pcm_s8": 1, "pcm_s16be": 2, "pcm_s24be": 3, "pcm_s32be": 4},
                          [(1, 8000), (1, 44100), (2, 22050), (2, 48000)])
    cases += [case("aiff-pcm", f"pcm_s16be_{ch}ch_48000.aiff", ch, 48000, "-c:a", "pcm_s16be",
                   duration=_duration(ch, 48000, 2)) for ch in CHANNELS]
    cases += [case("aiff-pcm", f"pcm_s16be_2ch_{rate}.aiff", 2, rate, "-c:a", "pcm_s16be",
                   duration=_duration(2, rate, 2)) for rate in (8000, 11025, 32000, 96000, 192000)]
    cases.append(case("aiff-pcm", "pcm_s16be_2ch_44100_tags.aiff", 2, 44100, "-c:a", "pcm_s16be", "-write_id3v2", "1",
                      *TAGS, duration=SHORT))
    cases.append(case("aiff-pcm", "pcm_s16be_2ch_44100_tiny.aiff", 2, 44100, "-c:a", "pcm_s16be", duration=0.01))
    aifc = _codec_matrix("aifc-pcm", "aifc", {"pcm_s16le": 2, "pcm_f32be": 4, "pcm_f64be": 8, "pcm_alaw": 1,
                                              "pcm_mulaw": 1},
                         [(1, 8000), (2, 22050), (2, 44100)])
    return [Group("aiff-pcm", "AIFF: PCM", "Big endian PCM in AIFF.", cases),
            Group("aifc-pcm", "AIFF-C: PCM", "AIFF-C compression types.", aifc)]


def caf() -> Group:
    codecs = {"pcm_s16be": 2, "pcm_s16le": 2, "pcm_s24be": 3, "pcm_s24le": 3, "pcm_s32be": 4, "pcm_s32le": 4,
              "pcm_f32be": 4, "pcm_f32le": 4, "pcm_f64be": 8, "pcm_f64le": 8, "pcm_alaw": 1, "pcm_mulaw": 1}
    cases = _codec_matrix("caf-pcm", "caf", codecs, [(1, 8000), (2, 22050), (2, 44100)])
    cases += [case("caf-pcm", f"pcm_s16le_{ch}ch_48000.caf", ch, 48000, "-c:a", "pcm_s16le",
                   duration=_duration(ch, 48000, 2)) for ch in CHANNELS]
    cases += [case("caf-pcm", f"pcm_s16le_2ch_{rate}.caf", 2, rate, "-c:a", "pcm_s16le",
                   duration=_duration(2, rate, 2)) for rate in (8000, 11025, 32000, 96000, 192000)]
    cases.append(case("caf-pcm", "pcm_s16le_2ch_44100_tags.caf", 2, 44100, "-c:a", "pcm_s16le", *TAGS, duration=SHORT))
    cases.append(case("caf-pcm", "mp3_2ch_44100.caf", 2, 44100, "-c:a", "libmp3lame", "-b:a", "128k"))
    return Group("caf-pcm", "CAF: PCM and other codecs", "Core Audio Format with every PCM encoding, channel counts and rates.", cases)


def mov_mkv() -> list[Group]:
    mov = _codec_matrix("mov-pcm", "mov", {"pcm_s16le": 2, "pcm_s16be": 2, "pcm_s24le": 3, "pcm_s24be": 3,
                                            "pcm_s32le": 4, "pcm_s32be": 4, "pcm_f32le": 4, "pcm_f32be": 4,
                                            "pcm_f64le": 8, "pcm_f64be": 8, "pcm_mulaw": 1, "pcm_alaw": 1,
                                            "pcm_u8": 1, "pcm_s8": 1},
                        [(1, 8000), (2, 22050), (2, 48000)])
    mov += [case("mov-pcm", f"pcm_s16le_{ch}ch_48000.mov", ch, 48000, "-c:a", "pcm_s16le",
                 duration=_duration(ch, 48000, 2)) for ch in CHANNELS]
    mkv = _codec_matrix("mkv-pcm", "mkv", {"pcm_s16le": 2, "pcm_s24le": 3, "pcm_s32le": 4, "pcm_f32le": 4,
                                            "pcm_f64le": 8, "pcm_s16be": 2, "pcm_s24be": 3, "pcm_s32be": 4,
                                            "pcm_u8": 1},
                        [(1, 8000), (2, 22050), (6, 48000)])
    return [Group("mov-pcm", "QuickTime: PCM", "PCM in an ISO base media file (sowt, twos, in24, in32, fl32, ulaw, alaw).", mov),
            Group("mkv-pcm", "Matroska: PCM", "PCM in Matroska.", mkv)]


def adpcm() -> Group:
    cases = []
    for codec in ("adpcm_ms", "adpcm_ima_wav"):
        for ch, rate in ((1, 8000), (1, 22050), (2, 11025), (2, 44100), (2, 48000)):
            cases.append(case("adpcm", f"{codec}_{ch}ch_{rate}.wav", ch, rate, "-c:a", codec,
                              duration=_duration(ch, rate, 1)))
        for block in (256, 512, 1024, 2048, 4096):
            cases.append(case("adpcm", f"{codec}_2ch_44100_block{block}.wav", 2, 44100, "-c:a", codec,
                              "-block_size", str(block), duration=SHORT))
        for source in ("noise", "clicks", "sweep", "silence"):
            cases.append(case("adpcm", f"{codec}_2ch_22050_{source}.wav", 2, 22050, "-c:a", codec, source=source,
                              duration=SHORT))
    for ext, fmt in (("mov", "mov"), ("caf", "caf")):
        for ch, rate in ((1, 22050), (2, 44100)):
            cases.append(case("adpcm", f"adpcm_ima_qt_{ch}ch_{rate}.{ext}", ch, rate, "-c:a", "adpcm_ima_qt",
                              "-f", fmt, duration=SHORT))
    for ch, rate in ((1, 22050), (2, 44100)):
        cases.append(case("adpcm", f"adpcm_yamaha_{ch}ch_{rate}.wav", ch, rate, "-c:a", "adpcm_yamaha",
                          duration=SHORT))
        cases.append(case("adpcm", f"adpcm_swf_{ch}ch_{rate}.flv", ch, rate, "-c:a", "adpcm_swf", "-f", "flv",
                          duration=SHORT))
    for bitrate in ("16k", "24k", "32k", "40k"):
        cases.append(case("adpcm", f"g726_1ch_8000_{bitrate}.wav", 1, 8000, "-c:a", "g726", "-b:a", bitrate,
                          duration=SHORT))
    cases.append(case("adpcm", "g722_1ch_16000.wav", 1, 16000, "-c:a", "g722", duration=SHORT))
    cases.append(case("adpcm", "adpcm_adx_2ch_44100.adx", 2, 44100, "-c:a", "adpcm_adx", duration=SHORT))
    return Group("adpcm", "ADPCM", "Adaptive PCM variants with block sizes and signals, in the containers that carry them.", cases)


def groups() -> list[Group]:
    return [wav(), wav_compressed(), *aiff(), caf(), *mov_mkv(), adpcm()]
