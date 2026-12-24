// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Integration tests for `FormatReader::select_tracks` on `IsoMp4Reader`.

use std::error::Error;
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use symphonia_core::errors;
use symphonia_core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia_core::io::{MediaSource, MediaSourceStream};
use symphonia_core::units::Timestamp;
use symphonia_format_isomp4::IsoMp4Reader;

const AUDIO_TRACK_ID: u32 = 1;
const VIDEO_TRACK_ID: u32 = 2;

/// Audio samples of the non-fragmented test file. Timestamps are 0, 1000, and 2000.
const AUDIO_SAMPLES: [&[u8]; 3] = [b"a000", b"a001", b"a002"];
/// Video samples of the non-fragmented test file. Timestamps are 0, 500, and 1000.
const VIDEO_SAMPLES: [&[u8]; 3] = [b"v0000", b"v00000", b"v000"];

/// Padding between the audio and video sample data in the non-fragmented test file.
const VIDEO_DATA_GAP: usize = 128 * 1024;

/// `MediaSource` over a byte buffer that records every range of bytes read from the source.
struct RecordingSource {
    data: Vec<u8>,
    pos: u64,
    log: Arc<ReadLog>,
}

#[derive(Default)]
struct ReadLog {
    reads: Mutex<Vec<(u64, usize)>>,
}

impl ReadLog {
    fn reads(&self) -> Vec<(u64, usize)> {
        match self.reads.lock() {
            Ok(reads) => reads.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn len(&self) -> usize {
        self.reads().len()
    }

    /// Returns `true` if any recorded read overlapped `start..end`.
    fn overlaps(&self, start: u64, end: u64) -> bool {
        self.reads().iter().any(|&(offset, len)| {
            let read_end = offset + len as u64;
            offset < end && start < read_end
        })
    }
}

impl RecordingSource {
    fn new(data: Vec<u8>) -> (Self, Arc<ReadLog>) {
        let log = Arc::new(ReadLog::default());
        (Self { data, pos: 0, log: Arc::clone(&log) }, log)
    }
}

impl Read for RecordingSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let len = self.data.len() as u64;

        if self.pos >= len {
            return Ok(0);
        }

        let start = self.pos as usize;
        let count = buf.len().min((len - self.pos) as usize);
        buf[..count].copy_from_slice(&self.data[start..start + count]);
        self.pos += count as u64;

        if let Ok(mut reads) = self.log.reads.lock() {
            reads.push((start as u64, count));
        }

        Ok(count)
    }
}

impl Seek for RecordingSource {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let new_pos = match pos {
            SeekFrom::Start(pos) => i128::from(pos),
            SeekFrom::End(offset) => self.data.len() as i128 + i128::from(offset),
            SeekFrom::Current(offset) => i128::from(self.pos) + i128::from(offset),
        };

        if new_pos < 0 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "seek before start"));
        }

        self.pos = new_pos as u64;
        Ok(self.pos)
    }
}

impl MediaSource for RecordingSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.data.len() as u64)
    }
}

fn push_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_be_bytes());
}

fn push_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_be_bytes());
}

fn push_u64(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_be_bytes());
}

fn atom(atom_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    push_u32(&mut out, (8 + payload.len()) as u32);
    out.extend_from_slice(atom_type);
    out.extend_from_slice(payload);
    out
}

fn ftyp() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(b"isom");
    payload.extend_from_slice(&0u32.to_be_bytes());
    payload.extend_from_slice(b"isom");
    payload.extend_from_slice(b"mp41");
    atom(b"ftyp", &payload)
}

fn mvhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut payload = vec![0u8; 4];
    push_u32(&mut payload, 0); // creation time
    push_u32(&mut payload, 0); // modification time
    push_u32(&mut payload, timescale);
    push_u32(&mut payload, duration);
    push_u32(&mut payload, 0x0001_0000); // rate
    push_u16(&mut payload, 0x0100); // volume
    atom(b"mvhd", &payload)
}

fn audio_sample_entry_sowt() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&[0; 6]); // reserved
    push_u16(&mut payload, 1); // data reference index
    push_u16(&mut payload, 0); // version
    payload.extend_from_slice(&[0; 6]); // revision, vendor
    push_u16(&mut payload, 2); // channel count
    push_u16(&mut payload, 16); // sample size
    payload.extend_from_slice(&[0; 4]); // compression id, packet size
    push_u32(&mut payload, 44100 << 16); // sample rate (16.16 fixed point)
    atom(b"sowt", &payload)
}

fn video_sample_entry_avc1(width: u16, height: u16) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&[0; 6]); // reserved
    push_u16(&mut payload, 1); // data reference index
    payload.extend_from_slice(&[0; 16]); // pre-defined, reserved
    push_u16(&mut payload, width);
    push_u16(&mut payload, height);
    push_u32(&mut payload, 0x0048_0000); // horizontal resolution
    push_u32(&mut payload, 0x0048_0000); // vertical resolution
    push_u32(&mut payload, 0); // reserved
    push_u16(&mut payload, 1); // frame count
    payload.push(0); // compressor name length
    payload.extend_from_slice(&[0; 31]); // compressor name
    push_u16(&mut payload, 0x0018); // depth
    push_u16(&mut payload, 0xffff); // pre-defined
    atom(b"avc1", &payload)
}

fn stbl(
    sample_entry: Vec<u8>,
    stts_entries: &[(u32, u32)],
    stsc_entries: &[(u32, u32, u32)],
    sample_sizes: &[u32],
    chunk_offsets: &[u32],
) -> Vec<u8> {
    let mut stsd_payload = vec![0u8; 4];
    push_u32(&mut stsd_payload, 1); // entry count
    stsd_payload.extend_from_slice(&sample_entry);

    let mut stts_payload = vec![0u8; 4];
    push_u32(&mut stts_payload, stts_entries.len() as u32);
    for &(sample_count, sample_delta) in stts_entries {
        push_u32(&mut stts_payload, sample_count);
        push_u32(&mut stts_payload, sample_delta);
    }

    let mut stsc_payload = vec![0u8; 4];
    push_u32(&mut stsc_payload, stsc_entries.len() as u32);
    for &(first_chunk, samples_per_chunk, sample_desc_idx) in stsc_entries {
        push_u32(&mut stsc_payload, first_chunk);
        push_u32(&mut stsc_payload, samples_per_chunk);
        push_u32(&mut stsc_payload, sample_desc_idx);
    }

    let mut stsz_payload = vec![0u8; 4];
    push_u32(&mut stsz_payload, 0); // variable sample sizes
    push_u32(&mut stsz_payload, sample_sizes.len() as u32);
    for &size in sample_sizes {
        push_u32(&mut stsz_payload, size);
    }

    let mut stco_payload = vec![0u8; 4];
    push_u32(&mut stco_payload, chunk_offsets.len() as u32);
    for &offset in chunk_offsets {
        push_u32(&mut stco_payload, offset);
    }

    let mut children = Vec::new();
    children.extend_from_slice(&atom(b"stsd", &stsd_payload));
    children.extend_from_slice(&atom(b"stts", &stts_payload));
    children.extend_from_slice(&atom(b"stsc", &stsc_payload));
    children.extend_from_slice(&atom(b"stsz", &stsz_payload));
    children.extend_from_slice(&atom(b"stco", &stco_payload));
    atom(b"stbl", &children)
}

fn trak(
    track_id: u32,
    timescale: u32,
    duration: u32,
    handler: &[u8; 4],
    stbl_atom: Vec<u8>,
    sound_media_header: bool,
) -> Vec<u8> {
    let mut tkhd_payload = vec![0u8; 4];
    push_u32(&mut tkhd_payload, 0); // creation time
    push_u32(&mut tkhd_payload, 0); // modification time
    push_u32(&mut tkhd_payload, track_id);
    push_u32(&mut tkhd_payload, 0); // reserved
    push_u32(&mut tkhd_payload, duration);
    push_u64(&mut tkhd_payload, 0); // reserved
    push_u16(&mut tkhd_payload, 0); // layer
    push_u16(&mut tkhd_payload, 0); // alternate group
    push_u16(&mut tkhd_payload, 0x0100); // volume

    let mut mdhd_payload = vec![0u8; 4];
    push_u32(&mut mdhd_payload, 0); // creation time
    push_u32(&mut mdhd_payload, 0); // modification time
    push_u32(&mut mdhd_payload, timescale);
    push_u32(&mut mdhd_payload, duration);
    push_u16(&mut mdhd_payload, 0x55c4); // language: "und"
    push_u16(&mut mdhd_payload, 0); // quality

    let mut hdlr_payload = vec![0u8; 4];
    hdlr_payload.extend_from_slice(&[0; 4]); // pre-defined
    hdlr_payload.extend_from_slice(handler);
    hdlr_payload.extend_from_slice(&[0; 12]); // reserved

    let mut minf_children = Vec::new();
    if sound_media_header {
        let mut smhd_payload = vec![0u8; 4];
        push_u16(&mut smhd_payload, 0); // balance
        push_u16(&mut smhd_payload, 0); // reserved
        minf_children.extend_from_slice(&atom(b"smhd", &smhd_payload));
    }
    minf_children.extend_from_slice(&stbl_atom);

    let mut mdia_children = Vec::new();
    mdia_children.extend_from_slice(&atom(b"mdhd", &mdhd_payload));
    mdia_children.extend_from_slice(&atom(b"hdlr", &hdlr_payload));
    mdia_children.extend_from_slice(&atom(b"minf", &minf_children));

    let mut trak_children = Vec::new();
    trak_children.extend_from_slice(&atom(b"tkhd", &tkhd_payload));
    trak_children.extend_from_slice(&atom(b"mdia", &mdia_children));
    atom(b"trak", &trak_children)
}

struct Mp4File {
    bytes: Vec<u8>,
    video_data: Range<u64>,
}

fn audio_sizes() -> Vec<u32> {
    AUDIO_SAMPLES.iter().map(|s| s.len() as u32).collect()
}

fn video_sizes() -> Vec<u32> {
    VIDEO_SAMPLES.iter().map(|s| s.len() as u32).collect()
}

/// Builds a minimal, non-fragmented MP4 with one 3-sample audio track and one 3-sample video
/// track. All samples of a track live in a single chunk. The audio chunk is at the start of the
/// `mdat` payload and the video chunk is placed `VIDEO_DATA_GAP` bytes later.
///
/// `video_chunk_offset_override` replaces the `stco` entry of the video track, which can be used
/// to point the video sample data beyond the end of the file.
fn multi_track_mp4(video_chunk_offset_override: Option<u32>) -> Mp4File {
    let timescale = 1000;

    let build_moov = |audio_offset: u32, video_offset: u32| -> Vec<u8> {
        let audio_stbl = stbl(
            audio_sample_entry_sowt(),
            &[(3, 1000)],
            &[(1, 3, 1)],
            &audio_sizes(),
            &[audio_offset],
        );
        let video_stbl = stbl(
            video_sample_entry_avc1(320, 240),
            &[(3, 500)],
            &[(1, 3, 1)],
            &video_sizes(),
            &[video_offset],
        );
        let audio_trak = trak(AUDIO_TRACK_ID, timescale, 3000, b"soun", audio_stbl, true);
        let video_trak = trak(VIDEO_TRACK_ID, timescale, 1500, b"vide", video_stbl, false);

        let mut moov_payload = mvhd(timescale, 3000);
        moov_payload.extend_from_slice(&audio_trak);
        moov_payload.extend_from_slice(&video_trak);
        atom(b"moov", &moov_payload)
    };

    let ftyp = ftyp();

    // The moov atom has a fixed size regardless of the chunk offset values, so a first pass with
    // placeholder offsets gives the header length needed to compute the real offsets.
    let placeholder_moov = build_moov(0, 0);
    let mdat_payload_pos = (ftyp.len() + placeholder_moov.len() + 8) as u32;
    let audio_offset = mdat_payload_pos;
    let video_offset =
        video_chunk_offset_override.unwrap_or(mdat_payload_pos + VIDEO_DATA_GAP as u32);
    let moov = build_moov(audio_offset, video_offset);

    let mut mdat_payload = Vec::new();
    for sample in AUDIO_SAMPLES {
        mdat_payload.extend_from_slice(sample);
    }
    mdat_payload.resize(VIDEO_DATA_GAP, 0);
    for sample in VIDEO_SAMPLES {
        mdat_payload.extend_from_slice(sample);
    }
    let mdat = atom(b"mdat", &mdat_payload);

    let data_start = (ftyp.len() + moov.len() + 8) as u64;
    let video_len: u64 = video_sizes().iter().map(|&s| u64::from(s)).sum();
    let video_start = data_start + VIDEO_DATA_GAP as u64;

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&ftyp);
    bytes.extend_from_slice(&moov);
    bytes.extend_from_slice(&mdat);

    Mp4File { bytes, video_data: video_start..video_start + video_len }
}

fn traf(track_id: u32, base_data_offset: u64, sample_size: u32, sample_duration: u32) -> Vec<u8> {
    // tfhd flags: base-data-offset-present (0x1), default-sample-duration-present (0x8),
    // default-sample-size-present (0x10).
    let mut tfhd_payload = vec![0, 0, 0, 0x19];
    push_u32(&mut tfhd_payload, track_id);
    push_u64(&mut tfhd_payload, base_data_offset);
    push_u32(&mut tfhd_payload, sample_duration);
    push_u32(&mut tfhd_payload, sample_size);

    // trun with one sample and no optional fields; the sample uses the tfhd defaults.
    let mut trun_payload = vec![0u8; 4];
    push_u32(&mut trun_payload, 1);

    let mut children = atom(b"tfhd", &tfhd_payload);
    children.extend_from_slice(&atom(b"trun", &trun_payload));
    atom(b"traf", &children)
}

fn moof(
    sequence_number: u32,
    audio_base: u64,
    video_base: u64,
    audio_size: u32,
    audio_duration: u32,
    video_size: u32,
    video_duration: u32,
) -> Vec<u8> {
    let mut mfhd_payload = vec![0u8; 4];
    push_u32(&mut mfhd_payload, sequence_number);

    let mut children = atom(b"mfhd", &mfhd_payload);
    children.extend_from_slice(&traf(AUDIO_TRACK_ID, audio_base, audio_size, audio_duration));
    children.extend_from_slice(&traf(VIDEO_TRACK_ID, video_base, video_size, video_duration));
    atom(b"moof", &children)
}

/// Builds a minimal fragmented MP4 with an audio track and a video track. There are two
/// `moof + mdat` fragments, each with one sample per track:
///
/// Fragment 1: audio ts 0, video ts 0. Fragment 2: audio ts 1000, video ts 500.
fn fragmented_mp4() -> Vec<u8> {
    let timescale = 1000;

    let empty_stbl = |sample_entry: Vec<u8>| -> Vec<u8> {
        let mut stsd_payload = vec![0u8; 4];
        push_u32(&mut stsd_payload, 1);
        stsd_payload.extend_from_slice(&sample_entry);

        let mut stts_payload = vec![0u8; 4];
        push_u32(&mut stts_payload, 0);
        let mut stsc_payload = vec![0u8; 4];
        push_u32(&mut stsc_payload, 0);
        let mut stsz_payload = vec![0u8; 4];
        push_u32(&mut stsz_payload, 0);
        push_u32(&mut stsz_payload, 0);

        let mut children = atom(b"stsd", &stsd_payload);
        children.extend_from_slice(&atom(b"stts", &stts_payload));
        children.extend_from_slice(&atom(b"stsc", &stsc_payload));
        children.extend_from_slice(&atom(b"stsz", &stsz_payload));
        atom(b"stbl", &children)
    };

    let audio_trak =
        trak(AUDIO_TRACK_ID, timescale, 2000, b"soun", empty_stbl(audio_sample_entry_sowt()), true);
    let video_trak = trak(
        VIDEO_TRACK_ID,
        timescale,
        1500,
        b"vide",
        empty_stbl(video_sample_entry_avc1(320, 240)),
        false,
    );

    let mut mvex_children = Vec::new();
    for (track_id, default_duration, default_size) in
        [(AUDIO_TRACK_ID, 1000u32, 4u32), (VIDEO_TRACK_ID, 500, 6)]
    {
        let mut payload = vec![0u8; 4];
        push_u32(&mut payload, track_id);
        push_u32(&mut payload, 1); // default sample description index
        push_u32(&mut payload, default_duration);
        push_u32(&mut payload, default_size);
        push_u32(&mut payload, 0); // default sample flags
        mvex_children.extend_from_slice(&atom(b"trex", &payload));
    }

    let mut moov_payload = mvhd(timescale, 2000);
    moov_payload.extend_from_slice(&audio_trak);
    moov_payload.extend_from_slice(&video_trak);
    moov_payload.extend_from_slice(&atom(b"mvex", &mvex_children));

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&ftyp());
    bytes.extend_from_slice(&atom(b"moov", &moov_payload));

    let fragments: [(&[u8], &[u8], u32, u32); 2] =
        [(b"f1a0", b"f1v000", 1000, 500), (b"f2a0", b"f2v000", 1000, 500)];

    for (index, (audio_sample, video_sample, audio_duration, video_duration)) in
        fragments.iter().enumerate()
    {
        let moof_start = bytes.len() as u64;

        // Build the moof once with dummy offsets to learn its size, then rebuild it with the real
        // absolute data offsets. The size does not depend on the offset values.
        let placeholder = moof(
            index as u32 + 1,
            0,
            0,
            audio_sample.len() as u32,
            *audio_duration,
            video_sample.len() as u32,
            *video_duration,
        );
        let mdat_payload_start = moof_start + placeholder.len() as u64 + 8;
        let real = moof(
            index as u32 + 1,
            mdat_payload_start,
            mdat_payload_start + audio_sample.len() as u64,
            audio_sample.len() as u32,
            *audio_duration,
            video_sample.len() as u32,
            *video_duration,
        );
        assert_eq!(placeholder.len(), real.len());

        let mut mdat_payload = Vec::new();
        mdat_payload.extend_from_slice(audio_sample);
        mdat_payload.extend_from_slice(video_sample);

        bytes.extend_from_slice(&real);
        bytes.extend_from_slice(&atom(b"mdat", &mdat_payload));
    }

    bytes
}

fn open(data: Vec<u8>) -> Result<(IsoMp4Reader<'static>, Arc<ReadLog>), Box<dyn Error>> {
    let (source, log) = RecordingSource::new(data);
    let mss = MediaSourceStream::new(Box::new(source), Default::default());
    let reader = IsoMp4Reader::try_new(mss, FormatOptions::default())?;
    Ok((reader, log))
}

type PacketSummary = (u32, i64, Vec<u8>);

fn collect_packets(reader: &mut IsoMp4Reader<'_>) -> errors::Result<Vec<PacketSummary>> {
    let mut packets = Vec::new();

    while let Some(packet) = reader.next_packet()? {
        packets.push((packet.track_id, packet.pts.get(), packet.data.to_vec()));
    }

    Ok(packets)
}

fn packet(track_id: u32, ts: i64, data: &[u8]) -> PacketSummary {
    (track_id, ts, data.to_vec())
}

fn all_packets() -> Vec<PacketSummary> {
    vec![
        packet(AUDIO_TRACK_ID, 0, AUDIO_SAMPLES[0]),
        packet(VIDEO_TRACK_ID, 0, VIDEO_SAMPLES[0]),
        packet(VIDEO_TRACK_ID, 500, VIDEO_SAMPLES[1]),
        packet(AUDIO_TRACK_ID, 1000, AUDIO_SAMPLES[1]),
        packet(VIDEO_TRACK_ID, 1000, VIDEO_SAMPLES[2]),
        packet(AUDIO_TRACK_ID, 2000, AUDIO_SAMPLES[2]),
    ]
}

fn audio_packets() -> Vec<PacketSummary> {
    vec![
        packet(AUDIO_TRACK_ID, 0, AUDIO_SAMPLES[0]),
        packet(AUDIO_TRACK_ID, 1000, AUDIO_SAMPLES[1]),
        packet(AUDIO_TRACK_ID, 2000, AUDIO_SAMPLES[2]),
    ]
}

fn video_packets() -> Vec<PacketSummary> {
    vec![
        packet(VIDEO_TRACK_ID, 0, VIDEO_SAMPLES[0]),
        packet(VIDEO_TRACK_ID, 500, VIDEO_SAMPLES[1]),
        packet(VIDEO_TRACK_ID, 1000, VIDEO_SAMPLES[2]),
    ]
}

#[test]
fn unfiltered_reader_returns_all_tracks_in_timestamp_order() -> Result<(), Box<dyn Error>> {
    let file = multi_track_mp4(None);
    let (mut reader, _log) = open(file.bytes)?;

    let track_ids: Vec<u32> = reader.tracks().iter().map(|track| track.id).collect();
    assert_eq!(track_ids, [AUDIO_TRACK_ID, VIDEO_TRACK_ID]);

    assert_eq!(collect_packets(&mut reader)?, all_packets());
    Ok(())
}

#[test]
fn select_audio_only_delivers_audio_and_does_not_read_video_samples() -> Result<(), Box<dyn Error>>
{
    let file = multi_track_mp4(None);
    let video_data = file.video_data.clone();
    let (mut reader, log) = open(file.bytes)?;

    reader.select_tracks(&[AUDIO_TRACK_ID])?;

    // Track discovery is unaffected by track selection.
    assert_eq!(reader.tracks().len(), 2);

    assert_eq!(collect_packets(&mut reader)?, audio_packets());
    assert!(
        !log.overlaps(video_data.start, video_data.end),
        "video sample data at {video_data:?} was read from the source"
    );

    Ok(())
}

#[test]
fn select_video_only_delivers_video() -> Result<(), Box<dyn Error>> {
    let file = multi_track_mp4(None);
    let (mut reader, _log) = open(file.bytes)?;

    reader.select_tracks(&[VIDEO_TRACK_ID])?;

    assert_eq!(collect_packets(&mut reader)?, video_packets());
    Ok(())
}

#[test]
fn empty_selection_delivers_no_packets_and_reads_no_sample_data() -> Result<(), Box<dyn Error>> {
    let file = multi_track_mp4(None);
    let (mut reader, log) = open(file.bytes)?;
    let reads_after_open = log.len();

    reader.select_tracks(&[])?;

    assert!(reader.next_packet()?.is_none());
    assert!(reader.next_packet()?.is_none());
    assert_eq!(log.len(), reads_after_open, "no sample data should be read from the source");

    Ok(())
}

#[test]
fn unknown_track_ids_are_ignored() -> Result<(), Box<dyn Error>> {
    let file = multi_track_mp4(None);
    let (mut reader, _log) = open(file.bytes)?;

    // Unknown IDs alongside a known ID do not affect delivery of the known track.
    reader.select_tracks(&[AUDIO_TRACK_ID, 0xdead_beef])?;
    assert_eq!(collect_packets(&mut reader)?, audio_packets());

    // A selection containing only unknown IDs selects no tracks.
    reader.select_tracks(&[0xdead_beef])?;
    assert!(reader.next_packet()?.is_none());

    Ok(())
}

#[test]
fn selecting_again_replaces_the_previous_selection() -> Result<(), Box<dyn Error>> {
    let file = multi_track_mp4(None);
    let (mut reader, _log) = open(file.bytes)?;

    reader.select_tracks(&[AUDIO_TRACK_ID])?;
    let first = reader.next_packet()?;
    let Some(first) = first else {
        panic!("expected an audio packet");
    };
    assert_eq!((first.track_id, first.pts.get()), (AUDIO_TRACK_ID, 0));

    // Replace the selection with the video track before reading any more packets.
    reader.select_tracks(&[VIDEO_TRACK_ID])?;
    assert_eq!(collect_packets(&mut reader)?, video_packets());

    Ok(())
}

#[test]
fn selection_persists_across_seek() -> Result<(), Box<dyn Error>> {
    let file = multi_track_mp4(None);
    let (mut reader, _log) = open(file.bytes)?;

    reader.select_tracks(&[AUDIO_TRACK_ID])?;

    let first = reader.next_packet()?;
    let Some(first) = first else {
        panic!("expected an audio packet");
    };
    assert_eq!((first.track_id, first.pts.get()), (AUDIO_TRACK_ID, 0));

    let seeked = reader.seek(
        SeekMode::Accurate,
        SeekTo::Timestamp { ts: Timestamp::new(1000), track_id: AUDIO_TRACK_ID },
    )?;
    assert_eq!(seeked.track_id, AUDIO_TRACK_ID);

    // Only the selected audio track is delivered after the seek; the video sample at the seek
    // position is skipped.
    assert_eq!(
        collect_packets(&mut reader)?,
        vec![
            packet(AUDIO_TRACK_ID, 1000, AUDIO_SAMPLES[1]),
            packet(AUDIO_TRACK_ID, 2000, AUDIO_SAMPLES[2]),
        ]
    );

    Ok(())
}

#[test]
fn selected_audio_skips_unreadable_video_sample_data() -> Result<(), Box<dyn Error>> {
    // Point the video track's chunk beyond the end of the file. Reading a video sample would fail.
    let file = multi_track_mp4(Some(0x0100_0000));

    // Without a selection, the reader attempts to read the video sample and fails.
    let (mut reader, _log) = open(file.bytes.clone())?;
    let first = reader.next_packet()?;
    let Some(first) = first else {
        panic!("expected an audio packet");
    };
    assert_eq!((first.track_id, first.pts.get()), (AUDIO_TRACK_ID, 0));
    assert!(matches!(reader.next_packet(), Err(errors::Error::IoError(_))));

    // With only the audio track selected, the unreadable video samples are skipped without being
    // read or reported as an error.
    let (mut reader, _log) = open(file.bytes)?;
    reader.select_tracks(&[AUDIO_TRACK_ID])?;
    assert_eq!(collect_packets(&mut reader)?, audio_packets());

    Ok(())
}

#[test]
fn fragmented_unfiltered_reader_returns_all_tracks() -> Result<(), Box<dyn Error>> {
    let (mut reader, _log) = open(fragmented_mp4())?;

    assert_eq!(
        collect_packets(&mut reader)?,
        vec![
            packet(AUDIO_TRACK_ID, 0, b"f1a0"),
            packet(VIDEO_TRACK_ID, 0, b"f1v000"),
            packet(VIDEO_TRACK_ID, 500, b"f2v000"),
            packet(AUDIO_TRACK_ID, 1000, b"f2a0"),
        ]
    );

    Ok(())
}

#[test]
fn fragmented_select_audio_skips_video_across_fragments() -> Result<(), Box<dyn Error>> {
    let (mut reader, _log) = open(fragmented_mp4())?;

    reader.select_tracks(&[AUDIO_TRACK_ID])?;

    assert_eq!(
        collect_packets(&mut reader)?,
        vec![packet(AUDIO_TRACK_ID, 0, b"f1a0"), packet(AUDIO_TRACK_ID, 1000, b"f2a0"),]
    );

    Ok(())
}

#[test]
fn fragmented_empty_selection_delivers_no_packets() -> Result<(), Box<dyn Error>> {
    let (mut reader, _log) = open(fragmented_mp4())?;

    reader.select_tracks(&[])?;

    assert!(reader.next_packet()?.is_none());
    Ok(())
}
