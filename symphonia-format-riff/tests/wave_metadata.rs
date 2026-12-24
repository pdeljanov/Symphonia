// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;

use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::meta::StandardTag;
use symphonia_format_riff::WavReader;

fn chunk(tag: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(tag);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    // RIFF chunks are padded to an even number of bytes.
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn info_sub_chunk(tag: &[u8; 4], value: &str) -> Vec<u8> {
    // INFO strings are NUL-terminated.
    let mut payload = value.as_bytes().to_vec();
    payload.push(0);
    chunk(tag, &payload)
}

/// Builds a mono 16-bit PCM WAV file with a LIST/INFO chunk before the data chunk.
fn wave_with_info() -> Vec<u8> {
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
    fmt.extend_from_slice(&1u16.to_le_bytes()); // num_channels
    fmt.extend_from_slice(&8000u32.to_le_bytes()); // sample_rate
    fmt.extend_from_slice(&16000u32.to_le_bytes()); // avg_bytes_per_sec
    fmt.extend_from_slice(&2u16.to_le_bytes()); // block_align
    fmt.extend_from_slice(&16u16.to_le_bytes()); // bits_per_sample

    let mut info = Vec::new();
    info.extend_from_slice(b"INFO");
    info.extend_from_slice(&info_sub_chunk(b"INAM", "Test Title"));
    // "Test Artist!" plus its NUL terminator is 13 bytes, an odd length, which exercises the pad
    // byte between INFO sub-chunks.
    info.extend_from_slice(&info_sub_chunk(b"IART", "Test Artist!"));
    info.extend_from_slice(&info_sub_chunk(b"ICMT", "A comment"));

    let mut body = Vec::new();
    body.extend_from_slice(b"WAVE");
    body.extend_from_slice(&chunk(b"fmt ", &fmt));
    body.extend_from_slice(&chunk(b"LIST", &info));
    body.extend_from_slice(&chunk(b"data", &[0u8; 8]));

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

#[test]
fn wave_reader_returns_info_tags() {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(wave_with_info())), Default::default());
    let mut reader =
        WavReader::try_new(mss, FormatOptions::default()).expect("failed to open WAV stream");

    let mut metadata = reader.metadata();
    let revision = metadata.skip_to_latest().expect("no metadata revision");

    let title = revision.media.tags.iter().find_map(|tag| match &tag.std {
        Some(StandardTag::TrackTitle(title)) => Some(title.as_str()),
        _ => None,
    });
    let artist = revision.media.tags.iter().find_map(|tag| match &tag.std {
        Some(StandardTag::Artist(artist)) => Some(artist.as_str()),
        _ => None,
    });

    assert_eq!(title, Some("Test Title"));
    assert_eq!(artist, Some("Test Artist!"));
}
