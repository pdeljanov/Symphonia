"""Lossy codecs with many code paths: MP3, MP2, AAC, Vorbis, Opus."""

from __future__ import annotations

from model import COVER_ARGS, POST_CONCAT, STRESS_SOURCES, TAGS, Case, Group, Post, case

SHORT = 0.5
AAC_RATES = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000]


def mp3() -> Group:
    g = "mp3"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, *args: str, **kw) -> None:
        cases.append(case(g, name, ch, rate, "-c:a", "libmp3lame", *args, **kw))

    for kbps in (32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320):
        add(f"mp3_cbr{kbps}_2ch_44100.mp3", 2, 44100, "-b:a", f"{kbps}k", duration=SHORT)
    for rate in (32000, 48000):
        for kbps in (64, 192):
            add(f"mp3_cbr{kbps}_2ch_{rate}.mp3", 2, rate, "-b:a", f"{kbps}k", duration=SHORT)
    for rate in (16000, 22050, 24000):
        for kbps in (16, 32, 64, 128):
            add(f"mp3_cbr{kbps}_2ch_{rate}.mp3", 2, rate, "-b:a", f"{kbps}k", duration=SHORT)
    for rate in (8000, 11025, 12000):
        for kbps in (8, 16, 32):
            add(f"mp3_cbr{kbps}_2ch_{rate}.mp3", 2, rate, "-b:a", f"{kbps}k", duration=SHORT)
    for rate, kbps in ((44100, 96), (48000, 64), (32000, 64), (22050, 32), (16000, 24), (11025, 16), (8000, 16)):
        add(f"mp3_cbr{kbps}_1ch_{rate}.mp3", 1, rate, "-b:a", f"{kbps}k", duration=SHORT)
    for q in range(10):
        add(f"mp3_vbr_q{q}_2ch_44100.mp3", 2, 44100, "-q:a", str(q), duration=SHORT)
    add("mp3_vbr_q4_1ch_22050.mp3", 1, 22050, "-q:a", "4", duration=SHORT)
    add("mp3_abr128_2ch_44100.mp3", 2, 44100, "-abr", "1", "-b:a", "128k", duration=SHORT)
    for level in (0, 2, 5, 9):
        add(f"mp3_cbr128_2ch_44100_cl{level}.mp3", 2, 44100, "-b:a", "128k", "-compression_level", str(level),
            duration=SHORT)
    add("mp3_cbr128_simple_stereo.mp3", 2, 44100, "-b:a", "128k", "-joint_stereo", "0", duration=SHORT)
    add("mp3_cbr128_joint_stereo.mp3", 2, 44100, "-b:a", "128k", "-joint_stereo", "1", duration=SHORT)
    add("mp3_cbr128_lowpass4k.mp3", 2, 44100, "-b:a", "128k", "-cutoff", "4000", duration=SHORT)
    add("mp3_cbr128_no_xing.mp3", 2, 44100, "-b:a", "128k", "-write_xing", "0", duration=SHORT)
    add("mp3_cbr128_no_reservoir.mp3", 2, 44100, "-b:a", "128k", "-reservoir", "0", duration=SHORT)
    add("mp3_cbr128_copyright_original.mp3", 2, 44100, "-b:a", "128k", "-copyright", "1", "-original", "1",
        duration=SHORT)
    for version in (3, 4):
        add(f"mp3_cbr128_id3v2_{version}.mp3", 2, 44100, "-b:a", "128k", "-id3v2_version", str(version), *TAGS,
            duration=SHORT)
    add("mp3_cbr128_id3v1_id3v2.mp3", 2, 44100, "-b:a", "128k", "-write_id3v1", "1", *TAGS, duration=SHORT)
    add("mp3_cbr128_cover.mp3", 2, 44100, "-b:a", "128k", *COVER_ARGS, *TAGS, duration=SHORT, video=True)
    for source in STRESS_SOURCES:
        add(f"mp3_cbr128_2ch_44100_{source}.mp3", 2, 44100, "-b:a", "128k", source=source, duration=SHORT)
    add("mp3_cbr128_2ch_22050_clicks.mp3", 2, 22050, "-b:a", "64k", source="clicks", duration=SHORT)
    add("mp3_cbr16_1ch_8000_tiny.mp3", 1, 8000, "-b:a", "16k", duration=0.05)
    add("mp3_cbr32_1ch_22050_long.mp3", 1, 22050, "-b:a", "32k", duration=40)
    add("mp3_cbr128_2ch_44100.mkv", 2, 44100, "-b:a", "128k", duration=SHORT)
    add("mp3_cbr128_2ch_44100.mp4", 2, 44100, "-b:a", "128k", duration=SHORT)
    add("mp3_cbr128_2ch_44100.mov", 2, 44100, "-b:a", "128k", "-f", "mov", duration=SHORT)
    add("mp3_cbr128_2ch_44100.mka", 2, 44100, "-b:a", "128k", duration=SHORT)
    return Group(g, "MP3", "Layer III in MPEG-1, MPEG-2, and MPEG-2.5: every bitrate and sample rate, CBR, VBR and ABR, stereo modes, short blocks (clicks), tags, and containers.", cases)


def mp2() -> Group:
    g = "mp2"
    cases = []
    for kbps in (32, 48, 64, 96, 128, 192, 256, 320, 384):
        cases.append(case(g, f"mp2_cbr{kbps}_2ch_44100.mp2", 2, 44100, "-c:a", "mp2", "-b:a", f"{kbps}k",
                          duration=SHORT))
    for rate in (32000, 48000, 22050, 24000, 16000):
        cases.append(case(g, f"mp2_cbr128_2ch_{rate}.mp2", 2, rate, "-c:a", "mp2", "-b:a",
                          "128k" if rate >= 32000 else "64k", duration=SHORT))
    for rate, kbps in ((44100, 96), (48000, 96), (22050, 48), (16000, 32)):
        cases.append(case(g, f"mp2_cbr{kbps}_1ch_{rate}.mp2", 1, rate, "-c:a", "mp2", "-b:a", f"{kbps}k",
                          duration=SHORT))
    for source in ("clicks", "noise", "silence", "clip", "sweep"):
        cases.append(case(g, f"mp2_cbr192_2ch_44100_{source}.mp2", 2, 44100, "-c:a", "mp2", "-b:a", "192k",
                          source=source, duration=SHORT))
    cases.append(case(g, "mp2_cbr192_2ch_44100.mkv", 2, 44100, "-c:a", "mp2", "-b:a", "192k", duration=SHORT))
    cases.append(case(g, "mp2_cbr192_2ch_44100.mov", 2, 44100, "-c:a", "mp2", "-b:a", "192k", "-f", "mov",
                      duration=SHORT))
    return Group(g, "MP2", "Layer II.", cases)


def aac() -> Group:
    g = "aac"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, *args: str, **kw) -> None:
        cases.append(case(g, name, ch, rate, "-c:a", "aac", *args, **kw))

    for rate in AAC_RATES:
        add(f"aac_lc_2ch_{rate}.aac", 2, rate, "-b:a", "128k" if rate >= 32000 else "48k", duration=SHORT)
        add(f"aac_lc_1ch_{rate}.m4a", 1, rate, "-b:a", "64k" if rate >= 32000 else "24k", duration=SHORT)
    for ch in range(1, 9):
        if ch < 8:
            add(f"aac_lc_{ch}ch_48000.aac", ch, 48000, "-b:a", f"{48 * ch}k", duration=0.3)
        add(f"aac_lc_{ch}ch_48000.m4a", ch, 48000, "-b:a", f"{48 * ch}k", duration=0.3)
    for kbps in (8, 16, 32, 64, 96, 192, 256, 320):
        add(f"aac_lc_2ch_44100_cbr{kbps}.m4a", 2, 44100, "-b:a", f"{kbps}k", duration=SHORT)
    for q in (0.1, 1, 3, 5):
        add(f"aac_lc_2ch_44100_vbr{q}.m4a", 2, 44100, "-q:a", str(q), duration=SHORT)
    for coder in ("twoloop", "fast"):
        add(f"aac_lc_2ch_44100_coder_{coder}.aac", 2, 44100, "-aac_coder", coder, "-b:a", "128k", duration=SHORT)
    for tool in ("ms", "is", "pns", "tns"):
        for value in (0, 1):
            add(f"aac_lc_2ch_44100_{tool}{value}.m4a", 2, 44100, f"-aac_{tool}", str(value), "-b:a", "96k",
                duration=SHORT)
    add("aac_lc_2ch_44100_cutoff4k.aac", 2, 44100, "-cutoff", "4000", "-b:a", "128k", duration=SHORT)
    add("aac_lc_2ch_44100_mpeg2.aac", 2, 44100, "-profile:a", "mpeg2_aac_low", "-b:a", "128k", duration=SHORT)
    for source in STRESS_SOURCES:
        add(f"aac_lc_2ch_44100_{source}.m4a", 2, 44100, "-b:a", "128k", source=source, duration=SHORT)
    add("aac_lc_2ch_44100_tags.m4a", 2, 44100, "-b:a", "128k", *TAGS, duration=SHORT)
    add("aac_lc_2ch_44100_cover.m4a", 2, 44100, "-b:a", "128k", *COVER_ARGS, *TAGS, duration=SHORT, video=True)
    add("aac_lc_2ch_44100_adts_id3.aac", 2, 44100, "-b:a", "128k", "-write_id3v2", "1", *TAGS, duration=SHORT)
    add("aac_lc_1ch_8000_tiny.aac", 1, 8000, "-b:a", "24k", duration=0.02)
    add("aac_lc_1ch_22050_long.m4a", 1, 22050, "-b:a", "32k", duration=40)
    for name, flags in (("faststart", "+faststart"), ("fragmented", "frag_keyframe+empty_moov"),
                        ("fragmented_dash", "frag_keyframe+empty_moov+default_base_moof"),
                        ("fragmented_every_frame", "frag_every_frame+empty_moov"),
                        ("no_default_flags", "+negative_cts_offsets+disable_chpl")):
        add(f"aac_lc_2ch_44100_{name}.mp4", 2, 44100, "-b:a", "128k", "-movflags", flags, duration=SHORT)
    add("aac_lc_2ch_44100_no_edit_list.m4a", 2, 44100, "-b:a", "128k", "-use_editlist", "0", duration=SHORT)
    for ext, fmt in (("mov", "mov"), ("3gp", "3gp"), ("3g2", "3g2"), ("m4b", "ipod"), ("mka", None), ("mkv", None)):
        args = ["-f", fmt] if fmt else []
        add(f"aac_lc_2ch_44100_container.{ext}", 2, 44100, "-b:a", "128k", *args, duration=SHORT)
    return Group(g, "AAC", "AAC-LC with every sample rate and channel count, bitrate, encoder tool (M/S, intensity, PNS, TNS), in ADTS, MP4 (progressive and fragmented), Matroska, and others.", cases)


def vorbis() -> Group:
    g = "vorbis"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, *args: str, **kw) -> None:
        cases.append(case(g, name, ch, rate, "-c:a", "libvorbis", *args, **kw))

    for q in range(-1, 11):
        add(f"vorbis_2ch_44100_q{q}.ogg", 2, 44100, "-q:a", str(q), duration=SHORT)
    for ch in range(1, 9):
        add(f"vorbis_{ch}ch_48000_q4.ogg", ch, 48000, "-q:a", "4", duration=0.3)
    for rate in (8000, 11025, 16000, 22050, 32000, 44100, 48000, 96000):
        add(f"vorbis_2ch_{rate}_q3.ogg", 2, rate, "-q:a", "3", duration=SHORT)
    for kbps in (48, 64, 128, 256, 500):
        add(f"vorbis_2ch_44100_managed{kbps}.ogg", 2, 44100, "-b:a", f"{kbps}k", duration=SHORT)
    add("vorbis_2ch_44100_bounded.ogg", 2, 44100, "-b:a", "128k", "-minrate", "96k", "-maxrate", "160k",
        duration=SHORT)
    add("vorbis_2ch_44100_cutoff.ogg", 2, 44100, "-q:a", "5", "-cutoff", "8000", duration=SHORT)
    add("vorbis_2ch_44100_iblock.ogg", 2, 44100, "-q:a", "5", "-iblock", "-5", duration=SHORT)
    for source in STRESS_SOURCES:
        add(f"vorbis_2ch_44100_q4_{source}.ogg", 2, 44100, "-q:a", "4", source=source, duration=SHORT)
    add("vorbis_2ch_44100_tags.ogg", 2, 44100, "-q:a", "3", *TAGS, duration=SHORT)
    add("vorbis_1ch_8000_tiny.ogg", 1, 8000, "-q:a", "3", duration=0.02)
    add("vorbis_1ch_22050_long.ogg", 1, 22050, "-q:a", "0", duration=40)
    add("vorbis_2ch_44100_small_pages.ogg", 2, 44100, "-q:a", "3", "-page_duration", "10000", duration=SHORT)
    add("vorbis_2ch_44100_big_pages.ogg", 2, 44100, "-q:a", "3", "-page_duration", "1000000", duration=SHORT)
    add("vorbis_2ch_44100_serial.ogg", 2, 44100, "-q:a", "3", "-serial_offset", "12345", duration=SHORT)
    add("vorbis_2ch_44100.oga", 2, 44100, "-q:a", "3", "-f", "ogg", duration=SHORT)
    for ext in ("mkv", "webm", "mka"):
        add(f"vorbis_2ch_44100_container.{ext}", 2, 44100, "-q:a", "3", duration=SHORT)
    first, second = "vorbis_2ch_44100_q3.ogg", "vorbis_1ch_22050_q3.ogg"
    add(first, 2, 44100, "-q:a", "3", duration=SHORT)
    add(second, 1, 22050, "-q:a", "3", duration=SHORT)
    cases.append(Case(g, "vorbis_chained_same_params.ogg", 2, 44100, (), post=Post(POST_CONCAT, names=(f"{g}/{first}", f"{g}/{first}")),
                      note="two links with the same parameters"))
    cases.append(Case(g, "vorbis_chained_different_params.ogg", 2, 44100, (), post=Post(POST_CONCAT, names=(f"{g}/{first}", f"{g}/{second}")),
                      note="two links with different channel count and rate"))
    return Group(g, "Vorbis", "Vorbis with every quality, channel count and rate, managed bitrate, Ogg page layouts, chained streams, and other containers.", cases)


def opus() -> Group:
    g = "opus"
    cases: list[Case] = []

    def add(name: str, ch: int, rate: int, *args: str, **kw) -> None:
        cases.append(case(g, name, ch, rate, "-c:a", "libopus", *args, **kw))

    for kbps in (6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256):
        add(f"opus_2ch_48000_{kbps}k.opus", 2, 48000, "-b:a", f"{kbps}k", duration=SHORT)
        add(f"opus_1ch_48000_{kbps}k.opus", 1, 48000, "-b:a", f"{kbps}k", duration=SHORT)
    layouts = {3: "3.0", 4: "quad", 5: "5.0", 6: "5.1", 7: "6.1", 8: "7.1"}
    for ch, layout in layouts.items():
        add(f"opus_{ch}ch_48000_family1.opus", ch, 48000, "-af", f"aformat=channel_layouts={layout}",
            "-mapping_family", "1", "-b:a", f"{48 * ch}k", duration=0.3)
    add("opus_2ch_48000_family255.opus", 2, 48000, "-mapping_family", "255", "-b:a", "128k", duration=SHORT)
    add("opus_6ch_48000_family255.opus", 6, 48000, "-mapping_family", "255", "-b:a", "256k", duration=0.3)
    for rate in (8000, 12000, 16000, 24000, 48000):
        add(f"opus_2ch_{rate}_input.opus", 2, rate, "-b:a", "64k", duration=SHORT)
    for duration_ms in ("2.5", "5", "10", "20", "40", "60", "80", "100", "120"):
        add(f"opus_2ch_48000_frame{duration_ms}ms.opus", 2, 48000, "-frame_duration", duration_ms, "-b:a", "96k",
            duration=SHORT)
    for app in ("voip", "audio", "lowdelay"):
        add(f"opus_2ch_48000_{app}.opus", 2, 48000, "-application", app, "-b:a", "64k", duration=SHORT)
    for vbr in ("off", "on", "constrained"):
        add(f"opus_2ch_48000_vbr_{vbr}.opus", 2, 48000, "-vbr", vbr, "-b:a", "64k", duration=SHORT)
    for cutoff in (4000, 6000, 8000, 12000, 20000):
        add(f"opus_2ch_48000_cutoff{cutoff}.opus", 2, 48000, "-cutoff", str(cutoff), "-b:a", "64k", duration=SHORT)
    add("opus_2ch_48000_fec_loss10.opus", 2, 48000, "-packet_loss", "10", "-fec", "1", "-b:a", "64k", duration=SHORT)
    add("opus_2ch_48000_dtx.opus", 2, 48000, "-dtx", "1", "-b:a", "32k", source="quiet", duration=SHORT)
    add("opus_2ch_48000_no_phase_inversion.opus", 2, 48000, "-apply_phase_inv", "0", "-b:a", "64k", duration=SHORT)
    for source in STRESS_SOURCES:
        add(f"opus_2ch_48000_{source}.opus", 2, 48000, "-b:a", "96k", source=source, duration=SHORT)
        add(f"opus_1ch_48000_{source}_voip.opus", 1, 48000, "-b:a", "24k", "-application", "voip", source=source,
            duration=SHORT)
    add("opus_2ch_48000_tags.opus", 2, 48000, "-b:a", "96k", *TAGS, duration=SHORT)
    add("opus_1ch_48000_tiny.opus", 1, 48000, "-b:a", "24k", duration=0.02)
    add("opus_1ch_48000_long.opus", 1, 48000, "-b:a", "16k", duration=40)
    add("opus_2ch_48000.ogg", 2, 48000, "-b:a", "96k", "-f", "ogg", duration=SHORT)
    add("opus_2ch_48000.oga", 2, 48000, "-b:a", "96k", "-f", "ogg", duration=SHORT)
    for ext in ("mkv", "mka", "webm", "mp4"):
        extra = ["-strict", "-2"] if ext == "mp4" else []
        add(f"opus_2ch_48000_container.{ext}", 2, 48000, "-b:a", "96k", *extra, duration=SHORT)
    first, second = "opus_2ch_48000_chain_a.opus", "opus_1ch_48000_chain_b.opus"
    add(first, 2, 48000, "-b:a", "64k", duration=SHORT)
    add(second, 1, 48000, "-b:a", "32k", duration=SHORT)
    cases.append(Case(g, "opus_chained_different_channels.opus", 2, 48000, (), post=Post(POST_CONCAT, names=(f"{g}/{first}", f"{g}/{second}"))))
    cases.append(Case(g, "opus_chained_same_params.opus", 2, 48000, (), post=Post(POST_CONCAT, names=(f"{g}/{first}", f"{g}/{first}"))))
    return Group(g, "Opus", "Opus with every bitrate, frame duration, application, bandwidth, channel mapping family, input rate, and signal, pre-skip and chained streams, and other containers.", cases)


def groups() -> list[Group]:
    return [mp3(), mp2(), aac(), vorbis(), opus()]
