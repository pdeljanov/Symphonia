// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;

use symphonia_core::errors::Error;
use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::meta::{MetadataRevision, RawValue, StandardTag};
use symphonia_format_riff::WavReader;

const BEXT_FIXED_LEN: usize = 602;
const MAX_CODING_HISTORY_LEN: usize = 65_536;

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

fn fmt_chunk() -> Vec<u8> {
    let mut fmt = Vec::new();
    fmt.extend_from_slice(&1u16.to_le_bytes()); // WAVE_FORMAT_PCM
    fmt.extend_from_slice(&1u16.to_le_bytes()); // num_channels
    fmt.extend_from_slice(&8000u32.to_le_bytes()); // sample_rate
    fmt.extend_from_slice(&16000u32.to_le_bytes()); // avg_bytes_per_sec
    fmt.extend_from_slice(&2u16.to_le_bytes()); // block_align
    fmt.extend_from_slice(&16u16.to_le_bytes()); // bits_per_sample
    chunk(b"fmt ", &fmt)
}

fn fixed_str(out: &mut Vec<u8>, value: &str, len: usize, pad: u8) {
    assert!(value.len() <= len);
    out.extend_from_slice(value.as_bytes());
    out.resize(out.len() + (len - value.len()), pad);
}

/// Builds a fixed portion of a `bext` chunk with non-trivial values in every field.
fn bext_fixed_payload() -> Vec<u8> {
    let mut out = Vec::new();
    fixed_str(&mut out, "Zoom H6 stereo recording", 256, 0);
    fixed_str(&mut out, "Zoom Corporation", 32, 0);
    // Odd-length value padded with spaces to exercise space padding removal.
    fixed_str(&mut out, "Z**1234", 32, b' ');
    fixed_str(&mut out, "2026-12-25", 10, 0);
    fixed_str(&mut out, "10:00:00", 8, 0);
    // Time reference low/high halves.
    out.extend_from_slice(&0x1234_5678u32.to_le_bytes());
    out.extend_from_slice(&0x0000_0009u32.to_le_bytes());
    // Version.
    out.extend_from_slice(&1u16.to_le_bytes());
    // UMID.
    for i in 0..64u8 {
        out.push(i);
    }
    // Loudness fields.
    out.extend_from_slice(&(-230i16).to_le_bytes());
    out.extend_from_slice(&115i16.to_le_bytes());
    out.extend_from_slice(&(-12i16).to_le_bytes());
    out.extend_from_slice(&(-150i16).to_le_bytes());
    out.extend_from_slice(&(-200i16).to_le_bytes());
    // Reserved.
    out.resize(out.len() + 180, 0);
    assert_eq!(out.len(), BEXT_FIXED_LEN);
    out
}

fn bext_payload(coding_history: &[u8]) -> Vec<u8> {
    let mut out = bext_fixed_payload();
    out.extend_from_slice(coding_history);
    out
}

/// Builds a mono 16-bit PCM WAV file containing the given chunks before the data chunk.
fn wave_with(chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"WAVE");
    body.extend_from_slice(&fmt_chunk());
    for c in chunks {
        body.extend_from_slice(c);
    }
    // Two audio frames.
    body.extend_from_slice(&chunk(b"data", &[0u8; 4]));

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn open(bytes: Vec<u8>) -> symphonia_core::errors::Result<WavReader<'static>> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    WavReader::try_new(mss, FormatOptions::default())
}

fn raw_tag<'a>(revision: &'a MetadataRevision, key: &str) -> Option<&'a RawValue> {
    revision.media.tags.iter().find(|tag| tag.raw.key == key).map(|tag| &tag.raw.value)
}

fn raw_string<'a>(revision: &'a MetadataRevision, key: &str) -> Option<&'a str> {
    match raw_tag(revision, key) {
        Some(RawValue::String(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn raw_binary<'a>(revision: &'a MetadataRevision, key: &str) -> Option<&'a [u8]> {
    match raw_tag(revision, key) {
        Some(RawValue::Binary(value)) => Some(value),
        _ => None,
    }
}

#[test]
fn wave_reader_parses_bext_chunk() {
    let coding_history = b"A=PCM,F=48000,W=24,M=stereo,T=Zoom H6\r\n";
    let bytes = wave_with(&[chunk(b"bext", &bext_payload(coding_history))]);
    let mut reader = open(bytes).expect("failed to open WAV stream");

    let mut metadata = reader.metadata();
    let revision = metadata.skip_to_latest().expect("no metadata revision");

    assert_eq!(raw_string(revision, "bext:description"), Some("Zoom H6 stereo recording"));
    assert_eq!(raw_string(revision, "bext:originator"), Some("Zoom Corporation"));
    assert_eq!(raw_string(revision, "bext:originator_reference"), Some("Z**1234"));
    assert_eq!(raw_string(revision, "bext:origination_date"), Some("2026-12-25"));
    assert_eq!(raw_string(revision, "bext:origination_time"), Some("10:00:00"));
    assert_eq!(
        raw_tag(revision, "bext:time_reference"),
        Some(&RawValue::UnsignedInt(0x9_1234_5678))
    );
    assert_eq!(raw_tag(revision, "bext:version"), Some(&RawValue::UnsignedInt(1)));

    let expected_umid: Vec<u8> = (0..64u8).collect();
    assert_eq!(raw_binary(revision, "bext:umid"), Some(expected_umid.as_slice()));

    assert_eq!(raw_tag(revision, "bext:loudness_value"), Some(&RawValue::SignedInt(-230)));
    assert_eq!(raw_tag(revision, "bext:loudness_range"), Some(&RawValue::SignedInt(115)));
    assert_eq!(raw_tag(revision, "bext:max_true_peak_level"), Some(&RawValue::SignedInt(-12)));
    assert_eq!(raw_tag(revision, "bext:max_momentary_loudness"), Some(&RawValue::SignedInt(-150)));
    assert_eq!(raw_tag(revision, "bext:max_short_term_loudness"), Some(&RawValue::SignedInt(-200)));
    assert_eq!(
        raw_string(revision, "bext:coding_history"),
        Some("A=PCM,F=48000,W=24,M=stereo,T=Zoom H6\r\n")
    );

    // The description is additionally exposed as a standard tag.
    let desc_std = revision.media.tags.iter().find_map(|tag| match &tag.std {
        Some(StandardTag::Description(desc)) => Some(desc.as_str()),
        _ => None,
    });
    assert_eq!(desc_std, Some("Zoom H6 stereo recording"));

    // The audio data following the bext chunk remains readable.
    let packet = reader.next_packet().expect("failed to read packet").expect("no packet");
    assert_eq!(packet.dur.get(), 2);
}

#[test]
fn bext_empty_fields_and_zero_umid_are_omitted() {
    let mut payload = Vec::new();
    fixed_str(&mut payload, "", 256, 0);
    fixed_str(&mut payload, "", 32, 0);
    fixed_str(&mut payload, "", 32, 0);
    fixed_str(&mut payload, "", 10, 0);
    fixed_str(&mut payload, "", 8, 0);
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    payload.extend_from_slice(&2u16.to_le_bytes());
    payload.resize(payload.len() + 64, 0); // UMID
    payload.resize(payload.len() + 10, 0); // Loudness
    payload.resize(payload.len() + 180, 0); // Reserved
    assert_eq!(payload.len(), BEXT_FIXED_LEN);

    let bytes = wave_with(&[chunk(b"bext", &payload)]);
    let mut reader = open(bytes).expect("failed to open WAV stream");

    let mut metadata = reader.metadata();
    let revision = metadata.skip_to_latest().expect("missing bext metadata");

    for key in [
        "bext:description",
        "bext:originator",
        "bext:originator_reference",
        "bext:origination_date",
        "bext:origination_time",
        "bext:umid",
        "bext:coding_history",
    ] {
        assert_eq!(raw_tag(revision, key), None, "unexpected tag {key}");
    }

    assert_eq!(raw_tag(revision, "bext:version"), Some(&RawValue::UnsignedInt(2)));
    assert_eq!(raw_tag(revision, "bext:time_reference"), Some(&RawValue::UnsignedInt(0)));
}

#[test]
fn bext_short_chunk_is_rejected() {
    let bytes = wave_with(&[chunk(b"bext", &[0u8; BEXT_FIXED_LEN - 1])]);
    let err = open(bytes).err().expect("bext chunk shorter than the fixed part must be rejected");
    assert!(matches!(err, Error::DecodeError(_)), "unexpected error: {err}");
}

#[test]
fn bext_truncated_fixed_part_is_rejected() {
    // Streaming RIFF (unknown parent length) followed by a bext chunk that claims the fixed part
    // is present, but the stream ends early.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(&fmt_chunk());
    bytes.extend_from_slice(b"bext");
    bytes.extend_from_slice(&(BEXT_FIXED_LEN as u32).to_le_bytes());
    bytes.extend_from_slice(&[0u8; 100]);

    let err = open(bytes).err().expect("truncated bext chunk must be rejected");
    assert!(matches!(err, Error::IoError(_)), "unexpected error: {err}");
}

#[test]
fn bext_invalid_length_does_not_over_allocate() {
    // A bext chunk with a bogus 32-bit length and a truncated payload must fail on read instead
    // of attempting to allocate ~4 GiB.
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(&fmt_chunk());
    bytes.extend_from_slice(b"bext");
    bytes.extend_from_slice(&0xffff_fff0u32.to_le_bytes());
    bytes.extend_from_slice(&bext_fixed_payload());
    bytes.extend_from_slice(&[0u8; 100]);

    let err = open(bytes).err().expect("bogus bext length must be rejected");
    assert!(matches!(err, Error::IoError(_)), "unexpected error: {err}");
}

#[test]
fn bext_coding_history_is_capped() {
    // Coding history longer than the cap is truncated, and the remaining bytes of the chunk are
    // skipped so that the following data chunk is still found.
    let history_len = MAX_CODING_HISTORY_LEN + 10;
    let payload = bext_payload(&vec![b'A'; history_len]);
    assert_eq!(payload.len(), BEXT_FIXED_LEN + history_len);

    let bytes = wave_with(&[chunk(b"bext", &payload)]);
    let mut reader = open(bytes).expect("failed to open WAV stream");

    let mut metadata = reader.metadata();
    let revision = metadata.skip_to_latest().expect("missing bext metadata");

    let history = raw_string(revision, "bext:coding_history").expect("missing coding history");
    assert_eq!(history.len(), MAX_CODING_HISTORY_LEN);
    assert!(history.bytes().all(|b| b == b'A'));

    let packet = reader.next_packet().expect("failed to read packet").expect("no packet");
    assert_eq!(packet.dur.get(), 2);
}
