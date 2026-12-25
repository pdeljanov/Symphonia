// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Verifies that a `MediaSource` that is `Send` but not `Sync` can be used end-to-end with the
//! default probe, a `MetadataReader`, and a `FormatReader`.

#![cfg(all(feature = "wav", feature = "id3v2"))]

use std::cell::Cell;
use std::io::{Read, Seek, SeekFrom};

use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::{MetadataOptions, MetadataReader, StandardTag};
use symphonia::core::units::Time;

const SAMPLE_RATE: u32 = 8_000;
const NUM_FRAMES: usize = 32;

/// A `MediaSource` that is `Send` but not `Sync` because it contains a `Cell`.
struct NotSyncSource {
    data: Vec<u8>,
    pos: usize,
    _not_sync: Cell<u8>,
}

impl NotSyncSource {
    fn new(data: Vec<u8>) -> Self {
        NotSyncSource { data, pos: 0, _not_sync: Cell::new(0) }
    }
}

impl Read for NotSyncSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.data.len() {
            return Ok(0);
        }

        let len = buf.len().min(self.data.len() - self.pos);
        buf[..len].copy_from_slice(&self.data[self.pos..self.pos + len]);
        self.pos += len;

        Ok(len)
    }
}

impl Seek for NotSyncSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let target = match pos {
            SeekFrom::Start(pos) => i128::from(pos),
            SeekFrom::End(off) => self.data.len() as i128 + i128::from(off),
            SeekFrom::Current(off) => self.pos as i128 + i128::from(off),
        };

        if target < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "invalid seek to a negative position",
            ));
        }

        self.pos = target as usize;

        Ok(self.pos as u64)
    }
}

impl MediaSource for NotSyncSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.data.len() as u64)
    }
}

/// Build a minimal 16-bit mono PCM WAVE file.
fn build_wav() -> Vec<u8> {
    let data_len = (NUM_FRAMES * 2) as u32;

    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    buf.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());

    for frame in 0..NUM_FRAMES {
        buf.extend_from_slice(&((frame as i16) * 100).to_le_bytes());
    }

    buf
}

/// Build a minimal ID3v2.3 tag containing a single `TIT2` (title) frame.
fn build_id3v2_title_tag(title: &str) -> Vec<u8> {
    let frame_len = 1 + title.len();
    let tag_len = 10 + frame_len;

    let mut buf = Vec::new();
    buf.extend_from_slice(b"ID3");
    buf.extend_from_slice(&[3, 0, 0]); // version 2.3.0, no flags
    buf.extend_from_slice(&[
        ((tag_len >> 21) & 0x7f) as u8,
        ((tag_len >> 14) & 0x7f) as u8,
        ((tag_len >> 7) & 0x7f) as u8,
        (tag_len & 0x7f) as u8,
    ]);
    buf.extend_from_slice(b"TIT2");
    buf.extend_from_slice(&(frame_len as u32).to_be_bytes());
    buf.extend_from_slice(&[0, 0]); // frame flags
    buf.push(0); // ISO-8859-1 text encoding
    buf.extend_from_slice(title.as_bytes());

    buf
}

fn assert_send<T: Send + ?Sized>() {}

#[test]
fn format_reader_accepts_not_sync_source() {
    // `FormatReader` trait objects remain `Send`, but no longer require `Sync`.
    assert_send::<Box<dyn FormatReader>>();

    let wav = build_wav();
    let src = NotSyncSource::new(wav.clone());
    let mss = MediaSourceStream::new(Box::new(src), Default::default());

    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .expect("probe should accept a !Sync MediaSource");

    assert_eq!(format.format_info().short_name, "wave");

    let track = format.default_track(TrackType::Audio).expect("missing audio track");
    let track_id = track.id;

    let mut packets = 0;
    let mut data_len = 0;
    while let Some(packet) = format.next_packet().expect("next_packet failed") {
        assert_eq!(packet.track_id, track_id);
        packets += 1;
        data_len += packet.data.len();
    }

    assert_eq!(packets, 1);
    assert_eq!(data_len, NUM_FRAMES * 2);

    // Seeking also goes through the !Sync source.
    let seeked = format
        .seek(SeekMode::Accurate, SeekTo::Time { time: Time::ZERO, track_id: Some(track_id) })
        .expect("seek failed");
    assert_eq!(seeked.actual_ts.get(), 0);

    let packet = format
        .next_packet()
        .expect("next_packet after seek failed")
        .expect("missing packet after seek");
    assert_eq!(packet.track_id, track_id);
    assert_eq!(packet.pts.get(), 0);
    assert_eq!(&packet.data[..], &wav[44..]);
}

#[test]
fn metadata_reader_accepts_not_sync_source() {
    // `MetadataReader` trait objects remain `Send`, but no longer require `Sync`.
    assert_send::<Box<dyn MetadataReader>>();

    let mut data = build_id3v2_title_tag("Not Sync Source");
    data.extend_from_slice(&build_wav());

    let src = NotSyncSource::new(data);
    let mss = MediaSourceStream::new(Box::new(src), Default::default());

    // The leading ID3v2 tag is read by an `Id3v2Reader` (`MetadataReader`), then the remaining
    // stream is handed to a `WavReader` (`FormatReader`).
    let mut format = symphonia::default::get_probe()
        .probe(&Hint::new(), mss, FormatOptions::default(), MetadataOptions::default())
        .expect("probe should accept a !Sync MediaSource");

    assert_eq!(format.format_info().short_name, "wave");

    let metadata = format.metadata();
    let revision = metadata.current().expect("missing metadata revision");
    assert_eq!(revision.media.tags.len(), 1);

    match &revision.media.tags[0].std {
        Some(StandardTag::TrackTitle(title)) => assert_eq!(title.as_str(), "Not Sync Source"),
        _ => panic!("missing TrackTitle standard tag"),
    }

    assert!(format.next_packet().expect("next_packet failed").is_some());
}
