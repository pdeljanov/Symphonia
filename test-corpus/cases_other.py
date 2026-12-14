"""Codecs Symphonia does not decode yet, container layouts, and damaged files."""

from __future__ import annotations

from model import (COVER_ARGS, POST_APPEND_JUNK, POST_EMPTY, POST_HEADER, POST_PREPEND_JUNK, POST_TRUNCATE,
                   STRESS_SOURCES, TAGS, Case, Group, Post, case)

SHORT = 0.5
AC3_BITRATES = [32, 48, 64, 96, 128, 192, 256, 320, 384, 448, 576, 640]


def ac3() -> Group:
    g = "ac3"
    cases: list[Case] = []
    for kbps in AC3_BITRATES:
        cases.append(case(g, f"ac3_2ch_48000_{kbps}k.ac3", 2, 48000, "-c:a", "ac3", "-b:a", f"{kbps}k", duration=SHORT))
    for ch in range(1, 7):
        cases.append(case(g, f"ac3_{ch}ch_48000.ac3", ch, 48000, "-c:a", "ac3", "-b:a", f"{64 * ch}k", duration=SHORT))
    for rate in (32000, 44100):
        cases.append(case(g, f"ac3_2ch_{rate}.ac3", 2, rate, "-c:a", "ac3", "-b:a", "192k", duration=SHORT))
    for name, opts in (("dialnorm", ["-dialnorm", "-20"]), ("drc", ["-dsur_mode", "2", "-room_type", "1", "-mixing_level", "105"]),
                       ("mixlev", ["-center_mixlev", "0.5", "-surround_mixlev", "0.5"]),
                       ("per_frame", ["-per_frame_metadata", "1"])):
        cases.append(case(g, f"ac3_6ch_48000_{name}.ac3", 6, 48000, "-c:a", "ac3", "-b:a", "448k", *opts,
                          duration=SHORT))
    for source in STRESS_SOURCES:
        cases.append(case(g, f"ac3_2ch_48000_{source}.ac3", 2, 48000, "-c:a", "ac3", "-b:a", "192k", source=source,
                          duration=SHORT))
    for ch, kbps in ((1, 96), (2, 192), (6, 448)):
        cases.append(case(g, f"eac3_{ch}ch_48000.eac3", ch, 48000, "-c:a", "eac3", "-b:a", f"{kbps}k", duration=SHORT))
    for ext in ("mp4", "mkv", "mka", "mov"):
        cases.append(case(g, f"ac3_2ch_48000_container.{ext}", 2, 48000, "-c:a", "ac3", "-b:a", "192k",
                          duration=SHORT))
    cases.append(case(g, "eac3_2ch_48000_container.mp4", 2, 48000, "-c:a", "eac3", "-b:a", "192k", duration=SHORT))
    return Group(g, "Dolby Digital", "AC-3 and E-AC-3 with every bitrate, layout, rate, and metadata option.", cases)


def other_codecs() -> list[Group]:
    dts = [case("dts", f"dts_{ch}ch_{rate}_{kbps}k.dts", ch, rate, "-c:a", "dca", "-strict", "-2", "-b:a", f"{kbps}k",
                duration=SHORT)
           for ch, rate, kbps in ((2, 48000, 768), (2, 44100, 768), (2, 48000, 1411), (6, 48000, 1536),
                                  (1, 48000, 384), (2, 32000, 768))]
    dts.append(case("dts", "dts_2ch_48000.mkv", 2, 48000, "-c:a", "dca", "-strict", "-2", "-b:a", "768k"))
    wma = [case("wma", f"{codec}_{ch}ch_{rate}_{kbps}k.wma", ch, rate, "-c:a", codec, "-b:a", f"{kbps}k", duration=SHORT)
           for codec in ("wmav1", "wmav2")
           for ch, rate, kbps in ((2, 44100, 128), (1, 22050, 48), (2, 48000, 192), (2, 22050, 64))]
    amr = [case("amr", f"amr_nb_1ch_8000_{kbps}.amr", 1, 8000, "-c:a", "libopencore_amrnb", "-b:a", f"{kbps}k",
                duration=SHORT) for kbps in ("4.75", "5.9", "7.4", "10.2", "12.2")]
    amr.append(case("amr", "amr_nb_1ch_8000.3gp", 1, 8000, "-c:a", "libopencore_amrnb", "-b:a", "12.2k", "-f", "3gp"))
    amr.append(case("amr", "amr_nb_1ch_8000.mkv", 1, 8000, "-c:a", "libopencore_amrnb", "-b:a", "12.2k"))
    misc = [
        case("misc", "g723_1_1ch_8000_6.3k.tco", 1, 8000, "-c:a", "g723_1", "-b:a", "6.3k", "-f", "g723_1"),
        case("misc", "nellymoser_1ch_8000.flv", 1, 8000, "-c:a", "nellymoser", "-f", "flv"),
        case("misc", "nellymoser_1ch_11025.flv", 1, 11025, "-c:a", "nellymoser", "-f", "flv"),
        case("misc", "nellymoser_1ch_16000.flv", 1, 16000, "-c:a", "nellymoser", "-f", "flv"),
        case("misc", "nellymoser_1ch_22050.flv", 1, 22050, "-c:a", "nellymoser", "-f", "flv"),
        case("misc", "nellymoser_1ch_44100.flv", 1, 44100, "-c:a", "nellymoser", "-f", "flv"),
        case("misc", "sbc_2ch_44100.sbc", 2, 44100, "-c:a", "sbc"),
        case("misc", "sbc_2ch_48000.sbc", 2, 48000, "-c:a", "sbc", "-b:a", "328k"),
        case("misc", "sbc_1ch_16000_msbc.sbc", 1, 16000, "-c:a", "sbc", "-msbc", "1"),
        case("misc", "dfpwm_1ch_48000.dfpwm", 1, 48000, "-c:a", "dfpwm"),
        case("misc", "dfpwm_1ch_32000.dfpwm", 1, 32000, "-c:a", "dfpwm"),
        case("misc", "adx_2ch_44100.adx", 2, 44100, "-c:a", "adpcm_adx"),
        case("misc", "adx_1ch_22050.adx", 1, 22050, "-c:a", "adpcm_adx"),
    ]
    return [Group("dts", "DTS", "DTS core.", dts), Group("wma", "WMA", "Windows Media Audio v1 and v2.", wma),
            Group("amr", "AMR", "Adaptive Multi-Rate narrowband.", amr),
            Group("misc", "Other codecs", "Speech and legacy codecs.", misc)]


def containers() -> list[Group]:
    other = []
    for codec, args in (("aac", ["-c:a", "aac", "-b:a", "128k"]), ("mp3", ["-c:a", "libmp3lame", "-b:a", "128k"]),
                        ("ac3", ["-c:a", "ac3", "-b:a", "192k"]), ("mp2", ["-c:a", "mp2", "-b:a", "192k"])):
        other.append(case("ts-flv-avi", f"{codec}_2ch_44100.ts", 2, 44100, *args, duration=SHORT))
    for codec, args in (("mp3", ["-c:a", "libmp3lame", "-b:a", "128k"]), ("aac", ["-c:a", "aac", "-b:a", "128k"]),
                        ("pcm_s16le", ["-c:a", "pcm_s16le"]), ("adpcm_swf", ["-c:a", "adpcm_swf"])):
        other.append(case("ts-flv-avi", f"{codec}_2ch_44100.flv", 2, 44100, *args, "-f", "flv", duration=SHORT))
    for codec, args in (("mp3", ["-c:a", "libmp3lame", "-b:a", "128k"]), ("pcm_s16le", ["-c:a", "pcm_s16le"]),
                        ("ac3", ["-c:a", "ac3", "-b:a", "192k"]), ("adpcm_ms", ["-c:a", "adpcm_ms"]),
                        ("aac", ["-c:a", "aac", "-b:a", "128k"])):
        other.append(case("ts-flv-avi", f"{codec}_2ch_44100.avi", 2, 44100, *args, duration=SHORT))
    other += [
        case("ts-flv-avi", "pcm_s16le_2ch_44100.w64", 2, 44100, "-c:a", "pcm_s16le", duration=SHORT),
        case("ts-flv-avi", "pcm_s24le_6ch_48000.w64", 6, 48000, "-c:a", "pcm_s24le", duration=0.1),
        case("ts-flv-avi", "pcm_s16be_2ch_44100.au", 2, 44100, "-c:a", "pcm_s16be", duration=SHORT),
        case("ts-flv-avi", "pcm_mulaw_1ch_8000.au", 1, 8000, "-c:a", "pcm_mulaw", duration=SHORT),
        case("ts-flv-avi", "pcm_s16le_2ch_44100.voc", 2, 44100, "-c:a", "pcm_s16le", duration=SHORT),
        case("ts-flv-avi", "pcm_s16le_2ch_44100.nut", 2, 44100, "-c:a", "pcm_s16le", duration=SHORT),
        case("ts-flv-avi", "pcm_s16le_2ch_44100.asf", 2, 44100, "-c:a", "wmav2", duration=SHORT),
        case("ts-flv-avi", "pcm_s16le_2ch_44100.rm", 2, 44100, "-c:a", "ac3", "-f", "rm", duration=SHORT),
    ]

    mkv = []
    for name, flags in (("cues_to_front", ["-cues_to_front", "1"]), ("reserved_index", ["-reserve_index_space", "8192"]),
                        ("live", ["-live", "1"]), ("no_crc", ["-write_crc32", "0"]), ("dash", ["-dash", "1"]),
                        ("small_clusters", ["-cluster_size_limit", "2000", "-cluster_time_limit", "100"]),
                        ("bitexact", ["-flags", "+bitexact"])):
        mkv.append(case("mkv-layout", f"mp3_2ch_44100_{name}.mkv", 2, 44100, "-c:a", "libmp3lame", "-b:a", "128k",
                        *flags, duration=2))
        mkv.append(case("mkv-layout", f"flac_2ch_44100_{name}.mkv", 2, 44100, "-c:a", "flac", *flags, duration=1))
        mkv.append(case("mkv-layout", f"aac_2ch_44100_{name}.mkv", 2, 44100, "-c:a", "aac", "-b:a", "128k", *flags,
                        duration=1))
    mkv.append(case("mkv-layout", "pcm_s16le_2ch_44100_tags.mkv", 2, 44100, "-c:a", "pcm_s16le", *TAGS, duration=SHORT))
    mkv.append(case("mkv-layout", "mp3_2ch_44100_cover.mkv", 2, 44100, "-c:a", "libmp3lame", *COVER_ARGS, *TAGS,
                    duration=SHORT, video=True))

    mp4 = []
    for name, flags in (("faststart", ["-movflags", "+faststart"]), ("frag_keyframe", ["-movflags", "frag_keyframe+empty_moov"]),
                        ("frag_every", ["-movflags", "frag_every_frame+empty_moov"]),
                        ("frag_dash", ["-movflags", "frag_keyframe+empty_moov+default_base_moof+global_sidx"]),
                        ("frag_duration", ["-movflags", "frag_keyframe+empty_moov", "-frag_duration", "100000"]),
                        ("no_editlist", ["-use_editlist", "0"]), ("btrt", ["-write_btrt", "1"]),
                        ("ismv", ["-f", "ismv"]), ("tmcd", ["-write_tmcd", "1"])):
        for codec, args in (("aac", ["-c:a", "aac", "-b:a", "128k"]), ("alac", ["-c:a", "alac"]),
                            ("mp3", ["-c:a", "libmp3lame", "-b:a", "128k"])):
            ext = "ismv" if name == "ismv" else "mp4"
            mp4.append(case("mp4-layout", f"{codec}_2ch_44100_{name}.{ext}", 2, 44100, *args, *flags, duration=SHORT))

    multi = [
        case("multitrack", "mkv_two_audio_aac_mp3.mkv", 2, 44100, "-c:a:0", "aac", "-b:a:0", "96k", "-c:a:1",
             "libmp3lame", "-b:a:1", "96k", second=("sweep", 1, 22050), duration=SHORT),
        case("multitrack", "mkv_two_audio_flac_pcm.mkv", 2, 44100, "-c:a:0", "flac", "-c:a:1", "pcm_s16le",
             second=("noise", 2, 48000), duration=SHORT),
        case("multitrack", "mp4_two_audio_aac.mp4", 2, 44100, "-c:a", "aac", "-b:a", "96k",
             second=("clicks", 2, 44100), duration=SHORT),
        case("multitrack", "ogg_vorbis_and_flac.ogg", 2, 44100, "-c:a:0", "libvorbis", "-c:a:1", "flac",
             second=("sweep", 2, 44100), duration=SHORT, note="two logical streams multiplexed in one Ogg"),
        case("multitrack", "ogg_vorbis_and_opus.ogg", 2, 48000, "-c:a:0", "libvorbis", "-c:a:1", "libopus",
             second=("sweep", 2, 48000), duration=SHORT),
        case("multitrack", "mkv_audio_video.mkv", 2, 44100, "-c:a", "aac", "-b:a", "96k", "-c:v", "mjpeg",
             duration=SHORT, video=True),
        case("multitrack", "mp4_audio_video.mp4", 2, 44100, "-c:a", "aac", "-b:a", "96k", "-c:v", "mpeg4",
             duration=SHORT, video=True),
        case("multitrack", "mov_audio_video.mov", 2, 44100, "-c:a", "pcm_s16le", "-c:v", "mjpeg", duration=SHORT,
             video=True),
        case("multitrack", "avi_audio_video.avi", 2, 44100, "-c:a", "libmp3lame", "-c:v", "mjpeg", duration=SHORT,
             video=True),
    ]
    return [Group("ts-flv-avi", "Other containers", "Containers Symphonia may not read yet.", other),
            Group("mkv-layout", "Matroska layouts", "Index placement, live streams, cluster sizes and checksums.", mkv),
            Group("mp4-layout", "MP4 layouts", "Fast start, fragmented files, edit lists and brands.", mp4),
            Group("multitrack", "Several tracks", "Files with more than one audio track, or with video.", multi)]


def damaged(sources: dict[str, tuple[str, int, int]]) -> Group:
    """Truncated and padded variants of files from other groups. A source is `group/name`."""
    cases: list[Case] = []
    for label, (path, ch, rate) in sources.items():
        ext = path.rsplit(".", 1)[1]
        for pct in (25, 50, 90):
            cases.append(Case("damaged", f"{label}_truncated{pct}.{ext}", ch, rate, (),
                              post=Post(POST_TRUNCATE, pct / 100, names=(path,))))
        for name, kind, amount in (("header_only", POST_HEADER, 64), ("junk_before", POST_PREPEND_JUNK, 1000),
                                   ("junk_after", POST_APPEND_JUNK, 5000)):
            cases.append(Case("damaged", f"{label}_{name}.{ext}", ch, rate, (), post=Post(kind, amount, names=(path,))))
    cases.append(Case("damaged", "empty.wav", 1, 8000, (), post=Post(POST_EMPTY)))
    return Group("damaged", "Damaged files", "Truncated files, files with only the start of the header, and junk bytes around the stream. Both decoders should decode the same prefix and not crash.", cases)


def groups() -> list[Group]:
    return [ac3(), *other_codecs(), *containers()]
