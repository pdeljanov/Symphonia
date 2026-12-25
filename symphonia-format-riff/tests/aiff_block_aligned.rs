// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;

use symphonia_core::codecs::CodecParameters;
use symphonia_core::codecs::audio::well_known::CODEC_ID_PCM_F32BE;
use symphonia_core::errors::{Error, Result, SeekErrorKind};
use symphonia_core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::units::{Duration, Timestamp};
use symphonia_format_riff::AiffReader;

/// 44100 Hz as an 80-bit extended precision float.
const SAMPLE_RATE_BYTES: [u8; 10] = [0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0];

fn chunk(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(tag);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    if body.len() & 1 == 1 {
        out.push(0);
    }
    out
}

fn comm_body(
    channels: u16,
    num_sample_frames: u32,
    sample_size: u16,
    compression: Option<&[u8; 4]>,
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&channels.to_be_bytes());
    body.extend_from_slice(&num_sample_frames.to_be_bytes());
    body.extend_from_slice(&sample_size.to_be_bytes());
    body.extend_from_slice(&SAMPLE_RATE_BYTES);
    if let Some(compression) = compression {
        body.extend_from_slice(compression);
        // Empty Pascal compression name plus its padding byte.
        body.push(0);
        body.push(0);
    }
    body
}

fn aiff_file(
    channels: u16,
    sample_size: u16,
    num_sample_frames: u32,
    block_size: u32,
    offset: u32,
    compression: Option<&[u8; 4]>,
    sound_data: &[u8],
) -> Vec<u8> {
    let mut ssnd_body = Vec::new();
    ssnd_body.extend_from_slice(&offset.to_be_bytes());
    ssnd_body.extend_from_slice(&block_size.to_be_bytes());
    ssnd_body.extend(std::iter::repeat_n(0xee, offset as usize));
    ssnd_body.extend_from_slice(sound_data);

    let mut body = Vec::new();
    body.extend_from_slice(if compression.is_some() { b"AIFC" } else { b"AIFF" });
    body.extend_from_slice(&chunk(
        b"COMM",
        &comm_body(channels, num_sample_frames, sample_size, compression),
    ));
    body.extend_from_slice(&chunk(b"SSND", &ssnd_body));

    let mut out = Vec::new();
    out.extend_from_slice(b"FORM");
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out
}

fn open(bytes: Vec<u8>) -> Result<AiffReader<'static>> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    AiffReader::try_new(mss, FormatOptions::default())
}

/// Pack complete frames into blocks of `block_size` bytes, filling any leftover space at the end
/// of a block with `pad`.
fn block_pack(frames: &[u8], frame_len: usize, block_size: usize, pad: u8) -> Vec<u8> {
    let frames_per_block = block_size / frame_len;
    let frame_count = frames.len() / frame_len;
    let mut out = Vec::new();
    let mut frame = 0;
    while frame < frame_count {
        let n = frames_per_block.min(frame_count - frame);
        out.extend_from_slice(&frames[frame * frame_len..(frame + n) * frame_len]);
        out.extend(std::iter::repeat_n(pad, block_size - n * frame_len));
        frame += n;
    }
    out
}

fn pcm16_be(num_frames: usize, channels: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for frame in 0..num_frames {
        for ch in 0..channels {
            let sample = (frame * channels + ch + 1) as i16;
            out.extend_from_slice(&sample.to_be_bytes());
        }
    }
    out
}

fn pcm24_be(num_frames: usize, channels: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for frame in 0..num_frames {
        for ch in 0..channels {
            let sample = (frame * channels + ch + 1) as u32;
            let bytes = sample.to_be_bytes();
            out.extend_from_slice(&bytes[1..4]);
        }
    }
    out
}

fn fl32_be(num_frames: usize, channels: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for frame in 0..num_frames {
        for ch in 0..channels {
            let sample = (frame * channels + ch + 1) as f32;
            out.extend_from_slice(&sample.to_be_bytes());
        }
    }
    out
}

#[derive(Debug, PartialEq, Eq)]
struct PacketSummary {
    pts: i64,
    dur: u64,
    trim_end: u64,
    data: Vec<u8>,
}

fn read_all_packets(reader: &mut AiffReader<'_>) -> Vec<PacketSummary> {
    let mut packets = Vec::new();
    while let Some(packet) = reader.next_packet().expect("failed to read packet") {
        assert_eq!(packet.trim_start, Duration::ZERO);
        packets.push(PacketSummary {
            pts: packet.pts.get(),
            dur: packet.dur.get(),
            trim_end: packet.trim_end.get(),
            data: packet.data.to_vec(),
        });
    }
    packets
}

#[test]
fn block_aligned_even_divide() {
    // Mono 16-bit, 4 frames per block, 8 frames in 2 blocks.
    let frames = pcm16_be(8, 1);
    let sound = block_pack(&frames, 2, 8, 0);
    let bytes = aiff_file(1, 16, 8, 8, 0, None, &sound);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFF");
    let track = &reader.tracks()[0];
    assert_eq!(track.num_frames, Some(8));
    assert_eq!(track.duration, Some(Duration::from(8u64)));

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 4, trim_end: 0, data: sound[0..8].to_vec() },
        PacketSummary { pts: 4, dur: 4, trim_end: 0, data: sound[8..16].to_vec() },
    ];
    assert_eq!(packets, expected);
}

#[test]
fn block_aligned_tail_padding_is_trimmed() {
    // Mono 16-bit, 10 frames packed into 3 blocks of 8 bytes (4 frames per block). The last block
    // holds 2 frames followed by 2 frames worth of padding.
    let frames = pcm16_be(10, 1);
    let sound = block_pack(&frames, 2, 8, 0xaa);
    assert_eq!(sound.len(), 24);
    let bytes = aiff_file(1, 16, 10, 8, 0, None, &sound);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFF");
    assert_eq!(reader.tracks()[0].num_frames, Some(10));
    assert_eq!(reader.tracks()[0].duration, Some(Duration::from(10u64)));

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 4, trim_end: 0, data: sound[0..8].to_vec() },
        PacketSummary { pts: 4, dur: 4, trim_end: 0, data: sound[8..16].to_vec() },
        PacketSummary { pts: 8, dur: 2, trim_end: 2, data: sound[16..24].to_vec() },
    ];
    assert_eq!(packets, expected);
    assert_eq!(packets.iter().map(|p| p.dur).sum::<u64>(), 10);
}

#[test]
fn block_aligned_multichannel_24_bit() {
    // Stereo 24-bit: 6 bytes per frame, 2 frames per 16-byte block, 4 bytes of padding per block.
    let frames = pcm24_be(5, 2);
    let sound = block_pack(&frames, 6, 16, 0xcc);
    assert_eq!(sound.len(), 48);
    let bytes = aiff_file(2, 24, 5, 16, 0, None, &sound);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFF");
    assert_eq!(reader.tracks()[0].num_frames, Some(5));

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 2, trim_end: 0, data: sound[0..16].to_vec() },
        PacketSummary { pts: 2, dur: 2, trim_end: 0, data: sound[16..32].to_vec() },
        PacketSummary { pts: 4, dur: 1, trim_end: 1, data: sound[32..48].to_vec() },
    ];
    assert_eq!(packets, expected);
}

#[test]
fn aifc_fl32_block_aligned() {
    // AIFC float32 mono: 4 bytes per frame, 3 frames per 14-byte block, 2 bytes of padding.
    let frames = fl32_be(7, 1);
    let sound = block_pack(&frames, 4, 14, 0x55);
    assert_eq!(sound.len(), 42);
    let bytes = aiff_file(1, 32, 7, 14, 0, Some(b"fl32"), &sound);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFC");
    let track = &reader.tracks()[0];
    assert_eq!(track.num_frames, Some(7));
    match track.codec_params {
        Some(CodecParameters::Audio(ref params)) => {
            assert_eq!(params.codec, CODEC_ID_PCM_F32BE);
            assert_eq!(params.sample_rate, Some(44100));
        }
        _ => panic!("expected audio codec parameters"),
    }

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 3, trim_end: 0, data: sound[0..14].to_vec() },
        PacketSummary { pts: 3, dur: 3, trim_end: 0, data: sound[14..28].to_vec() },
        PacketSummary { pts: 6, dur: 1, trim_end: 2, data: sound[28..42].to_vec() },
    ];
    assert_eq!(packets, expected);
}

#[test]
fn block_aligned_with_nonzero_offset() {
    let frames = pcm16_be(10, 1);
    let sound = block_pack(&frames, 2, 8, 0xaa);
    let bytes = aiff_file(1, 16, 10, 8, 512, None, &sound);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFF with offset");
    assert_eq!(reader.tracks()[0].num_frames, Some(10));

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 4, trim_end: 0, data: sound[0..8].to_vec() },
        PacketSummary { pts: 4, dur: 4, trim_end: 0, data: sound[8..16].to_vec() },
        PacketSummary { pts: 8, dur: 2, trim_end: 2, data: sound[16..24].to_vec() },
    ];
    assert_eq!(packets, expected);
}

#[test]
fn block_size_smaller_than_frame_is_rejected() {
    // 16-bit mono frame is 2 bytes; a block size of 1 byte cannot hold a complete frame.
    let frames = pcm16_be(4, 1);
    let bytes = aiff_file(1, 16, 4, 1, 0, None, &frames);
    match open(bytes).err() {
        Some(Error::DecodeError(_)) => {}
        other => panic!("expected a decode error, got {other:?}"),
    }

    // 24-bit stereo frame is 6 bytes; a block size of 5 bytes cannot hold a complete frame.
    let frames = pcm24_be(4, 2);
    let bytes = aiff_file(2, 24, 4, 5, 0, None, &frames);
    match open(bytes).err() {
        Some(Error::DecodeError(_)) => {}
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[test]
fn excessive_block_size_is_rejected() {
    // An untrusted block size must not be able to trigger a huge decoder buffer allocation.
    let frames = pcm16_be(4, 1);
    let bytes = aiff_file(1, 16, 4, u32::MAX, 0, None, &frames);
    match open(bytes).err() {
        Some(Error::DecodeError(_)) => {}
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[test]
fn seek_to_frame_midpoint_and_block_boundary() {
    // Mono 16-bit, 10 frames in 3 blocks of 8 bytes (4 frames per block).
    let frames = pcm16_be(10, 1);
    let sound = block_pack(&frames, 2, 8, 0xaa);
    let bytes = aiff_file(1, 16, 10, 8, 0, None, &sound);
    let mut reader = open(bytes).expect("failed to open block-aligned AIFF");

    // Seeking into the middle of a block lands on the start of that block.
    let seeked = reader
        .seek(SeekMode::Accurate, SeekTo::Timestamp { ts: Timestamp::new(5), track_id: 0 })
        .expect("seek failed");
    assert_eq!(seeked.required_ts, Timestamp::new(5));
    assert_eq!(seeked.actual_ts, Timestamp::new(4));

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 4, dur: 4, trim_end: 0, data: sound[8..16].to_vec() },
        PacketSummary { pts: 8, dur: 2, trim_end: 2, data: sound[16..24].to_vec() },
    ];
    assert_eq!(packets, expected);

    // Seeking to a block boundary lands on that exact block.
    let seeked = reader
        .seek(SeekMode::Accurate, SeekTo::Timestamp { ts: Timestamp::new(8), track_id: 0 })
        .expect("seek failed");
    assert_eq!(seeked.actual_ts, Timestamp::new(8));

    let packets = read_all_packets(&mut reader);
    assert_eq!(
        packets,
        vec![PacketSummary { pts: 8, dur: 2, trim_end: 2, data: sound[16..24].to_vec() }]
    );

    // Seeking back to the start reproduces the first packet.
    let seeked = reader
        .seek(SeekMode::Accurate, SeekTo::Timestamp { ts: Timestamp::new(0), track_id: 0 })
        .expect("seek failed");
    assert_eq!(seeked.actual_ts, Timestamp::new(0));
    let packet = reader.next_packet().expect("failed to read packet").expect("missing packet");
    assert_eq!(packet.pts, Timestamp::new(0));
    assert_eq!(packet.dur, Duration::from(4u64));
    assert_eq!(&packet.data[..], &sound[0..8]);

    // A timestamp beyond the declared number of sample frames is out-of-range.
    match reader.seek(SeekMode::Accurate, SeekTo::Timestamp { ts: Timestamp::new(11), track_id: 0 })
    {
        Err(Error::SeekError(SeekErrorKind::OutOfRange)) => {}
        other => panic!("expected an out-of-range seek error, got {other:?}"),
    }
}

#[test]
fn blocks_beyond_num_sample_frames_are_not_emitted() {
    // Declared 10 frames, but the sound data contains 4 full blocks (16 frames of capacity).
    let frames = pcm16_be(16, 1);
    let sound = block_pack(&frames, 2, 8, 0);
    assert_eq!(sound.len(), 32);
    let bytes = aiff_file(1, 16, 10, 8, 0, None, &sound);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFF");
    assert_eq!(reader.tracks()[0].num_frames, Some(10));

    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 4, trim_end: 0, data: sound[0..8].to_vec() },
        PacketSummary { pts: 4, dur: 4, trim_end: 0, data: sound[8..16].to_vec() },
        PacketSummary { pts: 8, dur: 2, trim_end: 2, data: sound[16..24].to_vec() },
    ];
    assert_eq!(packets, expected);
}

#[test]
fn truncated_sound_data_errors_without_panic() {
    let frames = pcm16_be(10, 1);
    let sound = block_pack(&frames, 2, 8, 0xaa);
    let mut bytes = aiff_file(1, 16, 10, 8, 0, None, &sound);

    // Cut the stream in the middle of the last block.
    bytes.truncate(bytes.len() - 5);
    assert!(open(bytes).is_err());
}

#[test]
fn block_aligned_incomplete_last_block_is_ignored() {
    // Only 2 complete blocks are present although 10 frames were declared.
    let frames = pcm16_be(10, 1);
    let sound = block_pack(&frames, 2, 8, 0xaa);
    let bytes = aiff_file(1, 16, 10, 8, 0, None, &sound[0..16]);

    let mut reader = open(bytes).expect("failed to open block-aligned AIFF");
    let packets = read_all_packets(&mut reader);
    let expected = vec![
        PacketSummary { pts: 0, dur: 4, trim_end: 0, data: sound[0..8].to_vec() },
        PacketSummary { pts: 4, dur: 4, trim_end: 0, data: sound[8..16].to_vec() },
    ];
    assert_eq!(packets, expected);
}

#[test]
fn blockless_data_is_unchanged() {
    // A regular AIFF file (block size 0) must keep the existing packetization behavior.
    let frames = pcm16_be(10, 1);
    let bytes = aiff_file(1, 16, 10, 0, 0, None, &frames);

    let mut reader = open(bytes).expect("failed to open AIFF");
    assert_eq!(reader.tracks()[0].num_frames, Some(10));
    assert_eq!(reader.tracks()[0].duration, Some(Duration::from(10u64)));

    let packets = read_all_packets(&mut reader);
    assert_eq!(packets, vec![PacketSummary { pts: 0, dur: 10, trim_end: 0, data: frames }]);
}
