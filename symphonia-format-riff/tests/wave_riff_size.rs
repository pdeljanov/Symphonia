// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;

use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::MediaSourceStream;
use symphonia_format_riff::WavReader;

/// Builds a mono 16-bit PCM WAV file with 8 samples. If `short_riff_len` is set, the RIFF chunk
/// length excludes the 8-byte data chunk header.
fn wave(short_riff_len: bool) -> Vec<u8> {
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
    fmt.extend_from_slice(&1u16.to_le_bytes()); // num_channels
    fmt.extend_from_slice(&8000u32.to_le_bytes()); // sample_rate
    fmt.extend_from_slice(&16000u32.to_le_bytes()); // avg_bytes_per_sec
    fmt.extend_from_slice(&2u16.to_le_bytes()); // block_align
    fmt.extend_from_slice(&16u16.to_le_bytes()); // bits_per_sample

    let data = [1u8, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 7, 0, 8, 0];

    let mut body = Vec::new();
    body.extend_from_slice(b"WAVE");
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    body.extend_from_slice(&fmt);
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(&data);

    // If requested, omit the 8-byte data chunk header from the RIFF chunk length.
    let mut riff_len = body.len();
    if short_riff_len {
        riff_len -= 8;
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(riff_len as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn open(bytes: Vec<u8>) -> symphonia_core::errors::Result<WavReader<'static>> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    WavReader::try_new(mss, FormatOptions::default())
}

#[test]
fn riff_length_omitting_data_header_is_accepted() {
    let mut reader = open(wave(true)).expect("failed to open WAV stream");

    let mut num_frames = 0;
    while let Some(packet) = reader.next_packet().expect("failed to read packet") {
        num_frames += packet.dur.get();
    }

    assert_eq!(num_frames, 8);
}

#[test]
fn chunk_extending_past_end_of_source_is_rejected() {
    let mut bytes = wave(false);

    // Claim the data chunk is one byte longer than the source.
    let data_len_pos = 12 + 8 + 16 + 4;
    let data_len = u32::from_le_bytes(bytes[data_len_pos..data_len_pos + 4].try_into().unwrap());
    bytes[data_len_pos..data_len_pos + 4].copy_from_slice(&(data_len + 1).to_le_bytes());

    assert!(open(bytes).is_err());
}
