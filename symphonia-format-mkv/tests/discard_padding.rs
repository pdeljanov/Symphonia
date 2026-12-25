// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Regression tests for Matroska `DiscardPadding` mapping onto packet trims.

use std::io::Cursor;

use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::packet::Packet;
use symphonia_core::units::Duration;
use symphonia_format_mkv::MkvReader;

const DEFAULT_TIMESTAMP_SCALE: u64 = 1_000_000;

const ID_EBML: &[u8] = &[0x1a, 0x45, 0xdf, 0xa3];
const ID_DOC_TYPE: &[u8] = &[0x42, 0x82];
const ID_SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];
const ID_INFO: &[u8] = &[0x15, 0x49, 0xa9, 0x66];
const ID_TIMESTAMP_SCALE: &[u8] = &[0x2a, 0xd7, 0xb1];
const ID_MUXING_APP: &[u8] = &[0x4d, 0x80];
const ID_WRITING_APP: &[u8] = &[0x57, 0x41];
const ID_TRACKS: &[u8] = &[0x16, 0x54, 0xae, 0x6b];
const ID_TRACK_ENTRY: &[u8] = &[0xae];
const ID_TRACK_NUMBER: &[u8] = &[0xd7];
const ID_TRACK_UID: &[u8] = &[0x73, 0xc5];
const ID_TRACK_TYPE: &[u8] = &[0x83];
const ID_CODEC_ID: &[u8] = &[0x86];
const ID_AUDIO: &[u8] = &[0xe1];
const ID_SAMPLING_FREQUENCY: &[u8] = &[0xb5];
const ID_CHANNELS: &[u8] = &[0x9f];
const ID_CLUSTER: &[u8] = &[0x1f, 0x43, 0xb6, 0x75];
const ID_TIMESTAMP: &[u8] = &[0xe7];
const ID_SIMPLE_BLOCK: &[u8] = &[0xa3];
const ID_BLOCK_GROUP: &[u8] = &[0xa0];
const ID_BLOCK: &[u8] = &[0xa1];
const ID_BLOCK_DURATION: &[u8] = &[0x9b];
const ID_DISCARD_PADDING: &[u8] = &[0x75, 0xa2];

/// Encode an EBML variable size integer with the leading marker bit.
fn vint_size(size: u64) -> Vec<u8> {
    let mut len = 1;
    while len < 8 && size >= (1u64 << (7 * len)) - 1 {
        len += 1;
    }

    let mut buf = vec![0u8; len];
    let mut value = size;
    for i in (0..len).rev() {
        buf[i] = (value & 0xff) as u8;
        value >>= 8;
    }
    buf[0] |= 0x80 >> (len - 1);
    buf
}

fn elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(id.len() + 8 + payload.len());
    buf.extend_from_slice(id);
    buf.extend_from_slice(&vint_size(payload.len() as u64));
    buf.extend_from_slice(payload);
    buf
}

fn uint(value: u64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let mut start = 0;
    while start < 7 && bytes[start] == 0 {
        start += 1;
    }
    bytes[start..].to_vec()
}

fn sint(value: i64) -> Vec<u8> {
    let bytes = value.to_be_bytes();
    let mut start = 0;
    while start < 7
        && ((bytes[start] == 0x00 && bytes[start + 1] & 0x80 == 0)
            || (bytes[start] == 0xff && bytes[start + 1] & 0x80 == 0x80))
    {
        start += 1;
    }
    bytes[start..].to_vec()
}

fn float(value: f64) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

/// Build a single-frame Block for track 1 with a zero relative timestamp.
fn frame_block(data: &[u8]) -> Vec<u8> {
    let mut buf = vec![0x81, 0x00, 0x00, 0x00];
    buf.extend_from_slice(data);
    buf
}

/// Build a two-frame Xiph-laced Block for track 1 with a zero relative timestamp.
fn xiph_laced_block(frames: &[&[u8]]) -> Vec<u8> {
    assert!(frames.len() >= 2);

    let mut buf = vec![0x81, 0x00, 0x00, 0x02, (frames.len() - 1) as u8];
    for frame in &frames[..frames.len() - 1] {
        assert!(frame.len() < 255);
        buf.push(frame.len() as u8);
    }
    for frame in frames {
        buf.extend_from_slice(frame);
    }
    buf
}

fn block_group(block: &[u8], duration: Option<u64>, discard_padding: Option<i64>) -> Vec<u8> {
    let mut body = elem(ID_BLOCK, block);

    if let Some(duration) = duration {
        body.extend_from_slice(&elem(ID_BLOCK_DURATION, &uint(duration)));
    }
    if let Some(padding) = discard_padding {
        body.extend_from_slice(&elem(ID_DISCARD_PADDING, &sint(padding)));
    }

    elem(ID_BLOCK_GROUP, &body)
}

/// Build a minimal single-track WebM file containing one cluster.
fn build_webm(timestamp_scale: u64, cluster_elements: &[Vec<u8>]) -> Vec<u8> {
    let mut info = elem(ID_TIMESTAMP_SCALE, &uint(timestamp_scale));
    info.extend_from_slice(&elem(ID_MUXING_APP, b"test"));
    info.extend_from_slice(&elem(ID_WRITING_APP, b"test"));

    let mut audio = elem(ID_SAMPLING_FREQUENCY, &float(48_000.0));
    audio.extend_from_slice(&elem(ID_CHANNELS, &uint(2)));

    let mut track = elem(ID_TRACK_NUMBER, &uint(1));
    track.extend_from_slice(&elem(ID_TRACK_UID, &uint(1)));
    track.extend_from_slice(&elem(ID_TRACK_TYPE, &uint(2)));
    track.extend_from_slice(&elem(ID_CODEC_ID, b"A_OPUS"));
    track.extend_from_slice(&elem(ID_AUDIO, &audio));

    let tracks = elem(ID_TRACKS, &elem(ID_TRACK_ENTRY, &track));

    let mut cluster_body = elem(ID_TIMESTAMP, &uint(0));
    for child in cluster_elements {
        cluster_body.extend_from_slice(child);
    }
    let cluster = elem(ID_CLUSTER, &cluster_body);

    let mut segment_body = elem(ID_INFO, &info);
    segment_body.extend_from_slice(&tracks);
    segment_body.extend_from_slice(&cluster);

    let mut file = elem(ID_EBML, &elem(ID_DOC_TYPE, b"webm"));
    file.extend_from_slice(&elem(ID_SEGMENT, &segment_body));
    file
}

fn read_packets(file: Vec<u8>) -> Vec<Packet> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(file)), Default::default());
    let mut reader = MkvReader::try_new(mss, FormatOptions::default()).expect("mkv reader");

    let mut packets = Vec::new();
    while let Some(packet) = reader.next_packet().expect("packet") {
        packets.push(packet);
    }
    packets
}

#[test]
fn positive_discard_padding_sets_trim_end() {
    // A 20 ms block of which 13.5 ms is padding at the end: 7 ms (7 ticks) is valid.
    let file = build_webm(
        DEFAULT_TIMESTAMP_SCALE,
        &[block_group(&frame_block(&[0xaa, 0xbb]), Some(7), Some(13_500_000))],
    );

    let packets = read_packets(file);

    assert_eq!(packets.len(), 1);
    let packet = &packets[0];
    assert_eq!(packet.dur, Duration::new(7));
    assert_eq!(packet.trim_start, Duration::ZERO);
    assert_eq!(packet.trim_end, Duration::new(13));
    assert_eq!(packet.block_dur(), Duration::new(20));
}

#[test]
fn negative_discard_padding_sets_trim_start() {
    let file = build_webm(
        DEFAULT_TIMESTAMP_SCALE,
        &[block_group(&frame_block(&[0xaa, 0xbb]), Some(7), Some(-13_500_000))],
    );

    let packets = read_packets(file);

    assert_eq!(packets.len(), 1);
    let packet = &packets[0];
    assert_eq!(packet.dur, Duration::new(7));
    assert_eq!(packet.trim_start, Duration::new(13));
    assert_eq!(packet.trim_end, Duration::ZERO);
}

#[test]
fn blocks_without_discard_padding_are_untrimmed() {
    let file = build_webm(
        DEFAULT_TIMESTAMP_SCALE,
        &[
            elem(ID_SIMPLE_BLOCK, &frame_block(&[0x01])),
            block_group(&frame_block(&[0x02]), Some(20), None),
            block_group(&frame_block(&[0x03]), Some(20), Some(0)),
        ],
    );

    let packets = read_packets(file);

    assert_eq!(packets.len(), 3);
    assert_eq!(packets[1].dur, Duration::new(20));
    assert_eq!(packets[2].dur, Duration::new(20));
    for packet in &packets {
        assert_eq!(packet.trim_start, Duration::ZERO);
        assert_eq!(packet.trim_end, Duration::ZERO);
    }
}

#[test]
fn discard_padding_is_converted_with_the_track_timebase() {
    // 10 ms ticks: 13.5 ms truncates to 1 tick.
    let coarse =
        build_webm(10_000_000, &[block_group(&frame_block(&[0x01]), Some(1), Some(13_500_000))]);
    let packets = read_packets(coarse);
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0].dur, Duration::new(1));
    assert_eq!(packets[0].trim_end, Duration::new(1));

    // 0.1 ms ticks: 13.5 ms is exactly 135 ticks.
    let fine =
        build_webm(100_000, &[block_group(&frame_block(&[0x01]), Some(70), Some(13_500_000))]);
    let packets = read_packets(fine);
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0].dur, Duration::new(70));
    assert_eq!(packets[0].trim_end, Duration::new(135));
}

#[test]
fn sub_tick_and_extreme_discard_padding_do_not_panic() {
    let file = build_webm(
        DEFAULT_TIMESTAMP_SCALE,
        &[
            // Positive padding smaller than one tick.
            block_group(&frame_block(&[0x01]), Some(20), Some(999_999)),
            // Negative padding smaller than one tick.
            block_group(&frame_block(&[0x02]), Some(20), Some(-999_999)),
            // Extremes of the signed element value must not overflow.
            block_group(&frame_block(&[0x03]), Some(20), Some(i64::MAX)),
            block_group(&frame_block(&[0x04]), Some(20), Some(i64::MIN)),
        ],
    );

    let packets = read_packets(file);

    assert_eq!(packets.len(), 4);

    // Sub-tick padding truncates to zero.
    assert_eq!(packets[0].trim_start, Duration::ZERO);
    assert_eq!(packets[0].trim_end, Duration::ZERO);
    assert_eq!(packets[1].trim_start, Duration::ZERO);
    assert_eq!(packets[1].trim_end, Duration::ZERO);

    // i64::MAX is positive (end padding); i64::MIN is negative (start padding).
    assert_eq!(packets[2].trim_start, Duration::ZERO);
    assert_eq!(packets[2].trim_end, Duration::new(i64::MAX.unsigned_abs() / 1_000_000));
    assert_eq!(packets[3].trim_start, Duration::new(i64::MIN.unsigned_abs() / 1_000_000));
    assert_eq!(packets[3].trim_end, Duration::ZERO);
}

#[test]
fn laced_block_applies_padding_to_boundary_frames() {
    let block = xiph_laced_block(&[&[0x11, 0x12], &[0x21, 0x22, 0x23]]);

    // Positive DiscardPadding is padding at the end of the block: last frame.
    let file =
        build_webm(DEFAULT_TIMESTAMP_SCALE, &[block_group(&block, Some(20), Some(13_500_000))]);
    let packets = read_packets(file);
    assert_eq!(packets.len(), 2);
    assert_eq!(packets[0].trim_start, Duration::ZERO);
    assert_eq!(packets[0].trim_end, Duration::ZERO);
    assert_eq!(packets[1].trim_start, Duration::ZERO);
    assert_eq!(packets[1].trim_end, Duration::new(13));

    // Negative DiscardPadding is padding at the beginning of the block: first frame.
    let file =
        build_webm(DEFAULT_TIMESTAMP_SCALE, &[block_group(&block, Some(20), Some(-13_500_000))]);
    let packets = read_packets(file);
    assert_eq!(packets.len(), 2);
    assert_eq!(packets[0].trim_start, Duration::new(13));
    assert_eq!(packets[0].trim_end, Duration::ZERO);
    assert_eq!(packets[1].trim_start, Duration::ZERO);
    assert_eq!(packets[1].trim_end, Duration::ZERO);
}
