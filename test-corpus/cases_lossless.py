"""Lossless codecs: FLAC, ALAC, WavPack, TTA, TrueHD."""

from __future__ import annotations

from model import COVER_ARGS, STRESS_SOURCES, TAGS, Case, Group, case

SHORT = 0.25
FLAC_RATES = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000]
FLAC_BLOCK_SIZES = [16, 32, 64, 128, 192, 256, 576, 1152, 2304, 4096, 4608, 8192, 16384]
SAMPLE_FMT = {16: "s16", 24: "s32"}


def flac() -> Group:
    g = "flac"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, *args: str, **kw) -> None:
        depth = [] if "-sample_fmt" in args else ["-sample_fmt", SAMPLE_FMT[16]]
        cases.append(case(g, name, ch, rate, "-c:a", "flac", *depth, *args, **kw))

    for ch in range(1, 9):
        for bits in (16, 24):
            add(f"flac_{ch}ch_{bits}bit_44100.flac", ch, 44100, "-sample_fmt", SAMPLE_FMT[bits], duration=SHORT)
    for rate in FLAC_RATES:
        add(f"flac_2ch_16bit_{rate}.flac", 2, rate, "-sample_fmt", "s16", duration=SHORT)
    add("flac_2ch_24bit_96000.flac", 2, 96000, "-sample_fmt", "s32", duration=SHORT)
    add("flac_2ch_24bit_192000.flac", 2, 192000, "-sample_fmt", "s32", duration=SHORT)
    for level in range(13):
        add(f"flac_2ch_16bit_44100_cl{level}.flac", 2, 44100, "-compression_level", str(level), duration=SHORT)
    for size in FLAC_BLOCK_SIZES:
        add(f"flac_2ch_16bit_44100_block{size}.flac", 2, 44100, "-frame_size", str(size), duration=SHORT)
    for lpc in ("none", "fixed", "levinson", "cholesky"):
        add(f"flac_2ch_16bit_44100_lpc_{lpc}.flac", 2, 44100, "-lpc_type", lpc, duration=SHORT)
    for mode in ("indep", "left_side", "right_side", "mid_side"):
        add(f"flac_2ch_16bit_44100_ch_{mode}.flac", 2, 44100, "-ch_mode", mode, duration=SHORT)
    for method in ("estimation", "2level", "4level", "8level", "search", "log"):
        add(f"flac_2ch_16bit_44100_order_{method}.flac", 2, 44100, "-prediction_order_method", method,
            duration=SHORT)
    add("flac_2ch_16bit_44100_exact_rice.flac", 2, 44100, "-exact_rice_parameters", "1", duration=SHORT)
    add("flac_2ch_16bit_44100_partitions.flac", 2, 44100, "-min_partition_order", "0", "-max_partition_order", "8",
        duration=SHORT)
    add("flac_2ch_16bit_44100_lpc_precision.flac", 2, 44100, "-lpc_coeff_precision", "15", duration=SHORT)
    add("flac_2ch_32bit_44100.flac", 2, 44100, "-sample_fmt", "s32", "-strict", "-2", "-bits_per_raw_sample", "32",
        duration=SHORT)
    for source in STRESS_SOURCES:
        add(f"flac_2ch_16bit_44100_{source}.flac", 2, 44100, source=source, duration=SHORT)
        add(f"flac_2ch_24bit_48000_{source}.flac", 2, 48000, "-sample_fmt", "s32", source=source, duration=SHORT)
    add("flac_2ch_16bit_44100_tags.flac", 2, 44100, *TAGS, duration=SHORT)
    add("flac_2ch_16bit_44100_cover.flac", 2, 44100, *COVER_ARGS, *TAGS, duration=SHORT, video=True)
    add("flac_1ch_16bit_8000_tiny.flac", 1, 8000, duration=0.01)
    add("flac_1ch_16bit_8000_long.flac", 1, 8000, duration=30)
    add("flac_2ch_16bit_44100_ogg.oga", 2, 44100, "-f", "ogg", duration=SHORT)
    add("flac_2ch_16bit_44100_ogg_tags.ogg", 2, 44100, "-f", "ogg", *TAGS, duration=SHORT)
    add("flac_2ch_16bit_44100.mkv", 2, 44100, duration=SHORT)
    add("flac_6ch_24bit_48000.mkv", 6, 48000, "-sample_fmt", "s32", duration=SHORT)
    add("flac_2ch_16bit_44100.mp4", 2, 44100, "-strict", "-2", duration=SHORT)
    return Group(g, "FLAC", "Native FLAC with every encoder setting that changes the bitstream (block sizes, predictors, channel modes, partitions), channel counts, rates, bit depths, and signals, plus FLAC in Ogg, Matroska and MP4.", cases)


def alac() -> Group:
    g = "alac"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, fmt: str, *args: str, **kw) -> None:
        cases.append(case(g, name, ch, rate, "-c:a", "alac", "-sample_fmt", fmt, *args, **kw))

    for ch in range(1, 9):
        add(f"alac_{ch}ch_16bit_44100.m4a", ch, 44100, "s16p", duration=SHORT)
        add(f"alac_{ch}ch_24bit_48000.m4a", ch, 48000, "s32p", duration=SHORT)
    for rate in (8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000):
        add(f"alac_2ch_16bit_{rate}.m4a", 2, rate, "s16p", duration=SHORT)
    for level in (0, 1, 2):
        add(f"alac_2ch_16bit_44100_cl{level}.m4a", 2, 44100, "s16p", "-compression_level", str(level),
            duration=SHORT)
    for order in (1, 2, 4, 6):
        add(f"alac_2ch_16bit_44100_minorder{order}.m4a", 2, 44100, "s16p", "-min_prediction_order", str(order),
            "-max_prediction_order", str(max(order, 6)), duration=SHORT)
    for source in STRESS_SOURCES:
        add(f"alac_2ch_16bit_44100_{source}.m4a", 2, 44100, "s16p", source=source, duration=SHORT)
        add(f"alac_2ch_24bit_48000_{source}.m4a", 2, 48000, "s32p", source=source, duration=SHORT)
    add("alac_2ch_16bit_44100_tags.m4a", 2, 44100, "s16p", *TAGS, duration=SHORT)
    add("alac_2ch_16bit_44100_cover.m4a", 2, 44100, "s16p", *COVER_ARGS, *TAGS, duration=SHORT, video=True)
    add("alac_2ch_16bit_44100_tiny.m4a", 2, 44100, "s16p", duration=0.01)
    add("alac_1ch_16bit_8000_long.m4a", 1, 8000, "s16p", duration=30)
    add("alac_2ch_16bit_44100.caf", 2, 44100, "s16p", duration=SHORT)
    add("alac_6ch_24bit_48000.caf", 6, 48000, "s32p", duration=SHORT)
    add("alac_2ch_16bit_44100.mov", 2, 44100, "s16p", "-f", "mov", duration=SHORT)
    add("alac_2ch_16bit_44100.mkv", 2, 44100, "s16p", duration=SHORT)
    add("alac_2ch_16bit_44100_fragmented.mp4", 2, 44100, "s16p", "-movflags", "frag_keyframe+empty_moov",
        duration=SHORT)
    return Group(g, "ALAC", "Apple Lossless with every channel count, rate, depth, and encoder setting, in MP4, CAF, and Matroska.", cases)


def wavpack() -> Group:
    g = "wavpack"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, *args: str, **kw) -> None:
        cases.append(case(g, name, ch, rate, "-c:a", "wavpack", *args, **kw))

    for ch in (1, 2, 3, 4, 6, 8):
        add(f"wavpack_{ch}ch_16bit_44100.wv", ch, 44100, "-sample_fmt", "s16p", duration=SHORT)
        add(f"wavpack_{ch}ch_24bit_48000.wv", ch, 48000, "-sample_fmt", "s32p", duration=SHORT)
    for rate in (8000, 16000, 22050, 32000, 44100, 48000, 96000, 192000):
        add(f"wavpack_2ch_16bit_{rate}.wv", 2, rate, "-sample_fmt", "s16p", duration=SHORT)
    add("wavpack_2ch_float_44100.wv", 2, 44100, "-sample_fmt", "fltp", duration=SHORT)
    add("wavpack_2ch_8bit_44100.wv", 2, 44100, "-sample_fmt", "u8p", duration=SHORT)
    for level in (0, 1, 2, 3):
        add(f"wavpack_2ch_16bit_44100_cl{level}.wv", 2, 44100, "-compression_level", str(level), duration=SHORT)
    add("wavpack_2ch_16bit_44100_joint_stereo.wv", 2, 44100, "-joint_stereo", "1", duration=SHORT)
    add("wavpack_1ch_16bit_44100_optimize_mono.wv", 1, 44100, "-optimize_mono", "1", duration=SHORT)
    for bitrate in ("64k", "128k", "320k"):
        add(f"wavpack_2ch_16bit_44100_hybrid_{bitrate}.wv", 2, 44100, "-b:a", bitrate, duration=SHORT)
    for source in STRESS_SOURCES:
        add(f"wavpack_2ch_16bit_44100_{source}.wv", 2, 44100, source=source, duration=SHORT)
    add("wavpack_2ch_16bit_44100_tags.wv", 2, 44100, *TAGS, duration=SHORT)
    add("wavpack_2ch_16bit_44100.mkv", 2, 44100, duration=SHORT)
    add("wavpack_2ch_16bit_44100.mka", 2, 44100, duration=SHORT)
    return Group(g, "WavPack", "WavPack lossless and hybrid, with every channel count, depth, and mode.", cases)


def tta_truehd() -> list[Group]:
    tta = [case("tta", f"tta_{ch}ch_{bits}bit_{rate}.tta", ch, rate, "-c:a", "tta", "-sample_fmt", fmt, duration=SHORT)
           for ch, bits, rate, fmt in ((1, 16, 44100, "s16"), (2, 16, 44100, "s16"), (2, 16, 8000, "s16"),
                                       (2, 16, 48000, "s16"), (2, 16, 96000, "s16"), (6, 16, 48000, "s16"),
                                       (2, 24, 48000, "s32"), (1, 8, 22050, "u8"))]
    tta += [case("tta", f"tta_2ch_16bit_44100_{src}.tta", 2, 44100, "-c:a", "tta", source=src, duration=SHORT)
            for src in STRESS_SOURCES]
    thd = []
    for codec, ext in (("truehd", "thd"), ("mlp", "mlp")):
        for ch, rate in ((2, 44100), (2, 48000), (2, 96000), (6, 48000), (8, 48000)):
            thd.append(case("truehd", f"{codec}_{ch}ch_{rate}.{ext}", ch, rate, "-c:a", codec, "-strict", "-2",
                            duration=0.1 if ch > 2 else SHORT))
    thd.append(case("truehd", "truehd_2ch_48000.mkv", 2, 48000, "-c:a", "truehd", "-strict", "-2", duration=SHORT))
    thd.append(case("truehd", "truehd_2ch_48000.mp4", 2, 48000, "-c:a", "truehd", "-strict", "-2", duration=SHORT))
    return [Group("tta", "TTA", "True Audio.", tta), Group("truehd", "TrueHD and MLP", "Dolby TrueHD and Meridian Lossless Packing.", thd)]


def groups() -> list[Group]:
    return [flac(), alac(), wavpack(), *tta_truehd()]
