use std::io::Cursor;

use symphonia_core::formats::FormatReader;
use symphonia_core::formats::{SeekMode, SeekTo};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::units::Time;
use symphonia_format_mkv::MkvReader;

// Minimal EBML/Matroska writer used to build synthetic test files.

fn vint_size(n: usize) -> Vec<u8> {
    if n < 0x7f {
        vec![0x80 | n as u8]
    } else if n < 0x3fff {
        vec![0x40 | (n >> 8) as u8, n as u8]
    } else if n < 0x1f_ffff {
        vec![0x20 | (n >> 16) as u8, (n >> 8) as u8, n as u8]
    } else {
        vec![0x10 | (n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8]
    }
}

fn elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut buf = id.to_vec();
    buf.extend(vint_size(payload.len()));
    buf.extend_from_slice(payload);
    buf
}

fn master(id: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    elem(id, &children.concat())
}

fn uint(id: &[u8], val: u64) -> Vec<u8> {
    let bytes = val.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1);
    elem(id, &bytes[start..])
}

fn string(id: &[u8], s: &str) -> Vec<u8> {
    elem(id, s.as_bytes())
}

fn float(id: &[u8], val: f64) -> Vec<u8> {
    elem(id, &val.to_be_bytes())
}

const TRACK_NUM: u8 = 1;

fn simple_block(rel_ts_ms: i16, data: &[u8]) -> Vec<u8> {
    let mut payload = vec![0x80 | TRACK_NUM];
    payload.extend_from_slice(&rel_ts_ms.to_be_bytes());
    payload.push(0x80); // keyframe
    payload.extend_from_slice(data);
    elem(&[0xA3], &payload)
}

fn block_group(rel_ts_ms: i16, dur_ms: u64, data: &[u8]) -> Vec<u8> {
    let mut payload = vec![0x80 | TRACK_NUM];
    payload.extend_from_slice(&rel_ts_ms.to_be_bytes());
    payload.push(0x00); // not a keyframe
    payload.extend_from_slice(data);
    master(&[0xA0], &[elem(&[0xA1], &payload), uint(&[0x9B], dur_ms)])
}

/// Builds a single-cluster Matroska file with a 16-bit PCM audio track. If `default_duration_ms`
/// is `None`, the track has no DefaultDuration and SimpleBlocks carry no duration.
fn build_mkv(blocks: &[Vec<u8>], default_duration_ms: Option<u64>) -> Vec<u8> {
    let ebml = master(
        &[0x1A, 0x45, 0xDF, 0xA3],
        &[
            uint(&[0x42, 0x86], 1),
            uint(&[0x42, 0xF7], 1),
            uint(&[0x42, 0xF2], 4),
            uint(&[0x42, 0xF3], 8),
            string(&[0x42, 0x82], "matroska"),
            uint(&[0x42, 0x87], 4),
            uint(&[0x42, 0x85], 2),
        ],
    );

    let info = master(
        &[0x15, 0x49, 0xA9, 0x66],
        &[
            uint(&[0x2A, 0xD7, 0xB1], 1_000_000),
            string(&[0x4D, 0x80], "test"),
            string(&[0x57, 0x41], "test"),
        ],
    );

    let audio =
        master(&[0xE1], &[float(&[0xB5], 8000.0), uint(&[0x9F], 1), uint(&[0x62, 0x64], 16)]);

    let mut track_children = vec![
        uint(&[0xD7], u64::from(TRACK_NUM)),
        uint(&[0x73, 0xC5], 1),
        uint(&[0x83], 2), // audio
        string(&[0x86], "A_PCM/INT/LIT"),
        audio,
    ];
    if let Some(ms) = default_duration_ms {
        track_children.push(uint(&[0x23, 0xE3, 0x83], ms * 1_000_000));
    }

    let tracks = master(&[0x16, 0x54, 0xAE, 0x6B], &[master(&[0xAE], &track_children)]);

    let mut cluster_children = vec![uint(&[0xE7], 0)];
    cluster_children.extend(blocks.iter().cloned());
    let cluster = master(&[0x1F, 0x43, 0xB6, 0x75], &cluster_children);

    let segment = master(&[0x18, 0x53, 0x80, 0x67], &[info, tracks, cluster]);

    [ebml, segment].concat()
}

fn open(data: Vec<u8>) -> MkvReader<'static> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(data)), Default::default());
    MkvReader::try_new(mss, Default::default()).expect("failed to open the test stream")
}

fn seek_to_ms(
    reader: &mut MkvReader<'static>,
    ms: i64,
) -> symphonia_core::errors::Result<symphonia_core::formats::SeekedTo> {
    let to = SeekTo::Time { time: Time::from_millis(ms), track_id: None };
    reader.seek(SeekMode::Accurate, to)
}

fn seek_ms(reader: &mut MkvReader<'static>, ms: i64) -> i64 {
    seek_to_ms(reader, ms).expect("seek failed").actual_ts.get()
}

#[test]
fn seek_without_frame_durations_lands_before_requested_ts() {
    // Blocks at 0, 20, 40, 60 and 80 ms with no duration information whatsoever.
    let blocks: Vec<Vec<u8>> =
        [0i16, 20, 40, 60, 80].iter().map(|&ts| simple_block(ts, &[0; 4])).collect();
    let data = build_mkv(&blocks, None);

    // 50 ms lies between the blocks at 40 ms and 60 ms. An accurate seek must land on the block
    // at 40 ms, the last one at or before the requested timestamp.
    let mut reader = open(data.clone());
    assert_eq!(seek_ms(&mut reader, 50), 40);
    assert_eq!(reader.next_packet().expect("next_packet failed").expect("unexpected end of stream").pts.get(), 40);
    assert_eq!(reader.next_packet().expect("next_packet failed").expect("unexpected end of stream").pts.get(), 60);

    // A timestamp exactly on a block boundary lands on that block.
    assert_eq!(seek_ms(&mut open(data.clone()), 60), 60);

    // A timestamp before the first block lands on the first block.
    assert_eq!(seek_ms(&mut open(data.clone()), 0), 0);

    // Without any duration information, the end of the stream is unknown, so a timestamp past
    // the last block lands on the last block.
    assert_eq!(seek_ms(&mut open(data), 500), 80);
}

#[test]
fn seek_with_default_frame_duration_lands_before_requested_ts() {
    let blocks: Vec<Vec<u8>> =
        [0i16, 20, 40, 60, 80].iter().map(|&ts| simple_block(ts, &[0; 4])).collect();
    let data = build_mkv(&blocks, Some(20));

    let mut reader = open(data.clone());
    assert_eq!(seek_ms(&mut reader, 50), 40);
    assert_eq!(reader.next_packet().expect("next_packet failed").expect("unexpected end of stream").pts.get(), 40);

    // The block at 40 ms lasts until 60 ms, so a seek to 60 ms lands before it.
    assert_eq!(seek_ms(&mut open(data.clone()), 60), 40);
    assert_eq!(seek_ms(&mut open(data.clone()), 0), 0);

    // A timestamp past the end of the stream is out of range.
    assert!(seek_to_ms(&mut open(data), 500).is_err());
}

#[test]
fn seek_with_block_group_duration_lands_before_requested_ts() {
    let blocks: Vec<Vec<u8>> =
        [0i16, 20, 40, 60, 80].iter().map(|&ts| block_group(ts, 20, &[0; 4])).collect();
    let data = build_mkv(&blocks, None);

    let mut reader = open(data.clone());
    assert_eq!(seek_ms(&mut reader, 50), 40);
    assert_eq!(reader.next_packet().expect("next_packet failed").expect("unexpected end of stream").pts.get(), 40);

    assert_eq!(seek_ms(&mut open(data.clone()), 60), 40);
    assert_eq!(seek_ms(&mut open(data.clone()), 0), 0);
    assert!(seek_to_ms(&mut open(data), 500).is_err());
}
