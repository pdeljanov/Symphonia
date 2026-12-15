// Symphonia Check Tool
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Seeking checks: seek to a position, decode from there, and compare against a full reference decode.

use std::fs::File;
use std::path::Path;

use log::warn;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::{Error, Result, SeekErrorKind};
use symphonia::core::formats::{SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::units::{Time, Timestamp};

use crate::decoder::DecoderInstance;
use crate::snr_db;

/// Lossy codecs need some frames to warm up after a seek before they match a full decode.
const WARMUP_FRAMES: usize = 4096;

/// The number of packets decoded before seeking, as a player that seeks while playing would have.
/// Some decoders keep stream parameters that only appear at the start of the stream.
const PRE_SEEK_PACKETS: usize = 8;

pub struct SeekedAudio {
    pub required_frame: i64,
    pub actual_ts: i64,
    pub channels: usize,
    pub samples: Vec<f32>,
}

/// Seeks to a time, then decodes the remainder of the stream, starting from the exact required
/// frame.
pub fn seek_and_decode(path: &Path, time: f64, gapless: bool) -> Result<SeekedAudio> {
    let mss = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let dec_opts = AudioDecoderOptions::default().gapless(gapless);

    let mut inst = DecoderInstance::try_open(mss, Default::default(), dec_opts)?;

    let seek_to = SeekTo::Time {
        time: Time::try_from_secs_f64(time).ok_or(Error::SeekError(SeekErrorKind::OutOfRange))?,
        track_id: Some(inst.track_id),
    };

    for _ in 0..PRE_SEEK_PACKETS {
        match inst.format.next_packet() {
            Ok(Some(packet)) if packet.track_id == inst.track_id => {
                let _ = inst.decoder.decode(&packet);
            }
            Ok(Some(_)) => (),
            _ => break,
        }
    }

    let seeked_to = inst.format.seek(SeekMode::Accurate, seek_to)?;
    inst.decoder.reset();

    let time_base = inst
        .format
        .tracks()
        .iter()
        .find(|track| track.id == inst.track_id)
        .and_then(|track| track.time_base)
        .ok_or(Error::SeekError(SeekErrorKind::Unseekable))?;

    let mut samples: Vec<f32> = Vec::new();
    let mut chunk: Vec<f32> = Vec::new();
    let mut channels = 0;

    // Timestamps are in the units of the timebase, which may differ from the sampling rate of the
    // decoded audio (e.g., for SBR). Convert them to frames of the decoded audio.
    let to_frames = |ts: i64, rate: u32| {
        let secs = time_base.calc_time(Timestamp::new(ts));
        secs.map(|time| (time.as_secs_f64() * f64::from(rate)).round() as i64).unwrap_or(0)
    };

    let mut required_frame = None;

    loop {
        let packet = match inst.format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(Error::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(err) => return Err(err),
        };

        if packet.track_id != inst.track_id {
            continue;
        }

        // The decoded frames of a gapless packet begin after the trimmed frames.
        let pts = packet.pts.get() + if gapless { packet.trim_start.get() as i64 } else { 0 };

        let buf = match inst.decoder.decode(&packet) {
            Ok(buf) => buf,
            Err(Error::DecodeError(err)) => {
                warn!("{err}");
                continue;
            }
            Err(err) => return Err(err),
        };

        channels = buf.spec().channels().count();
        let rate = buf.spec().rate();
        buf.copy_to_vec_interleaved(&mut chunk);

        // The first sample that should be output is the one that was required.
        let required =
            *required_frame.get_or_insert_with(|| to_frames(seeked_to.required_ts.get(), rate));

        let skip =
            (required - to_frames(pts, rate)).clamp(0, (chunk.len() / channels.max(1)) as i64);

        samples.extend_from_slice(&chunk[skip as usize * channels..]);
    }

    Ok(SeekedAudio {
        required_frame: required_frame.unwrap_or(0),
        actual_ts: seeked_to.actual_ts.get(),
        channels,
        samples,
    })
}

pub struct SeekComparison {
    pub required_frame: i64,
    pub compared_frames: u64,
    pub target_frames: u64,
    pub reference_frames: u64,
    pub snr_db: f64,
}

/// Compares audio decoded after a seek with the matching tail of a full reference decode.
pub fn compare_seek(
    path: &Path,
    time: f64,
    gapless: bool,
    reference: &[f32],
    ref_channels: usize,
) -> Result<SeekComparison> {
    let seeked = seek_and_decode(path, time, gapless)?;

    let channels = seeked.channels.max(1);
    let ref_start = usize::try_from(seeked.required_frame).unwrap_or(0) * ref_channels;
    let ref_tail = reference.get(ref_start..).unwrap_or(&[]);

    let warmup = WARMUP_FRAMES * channels;
    let tgt = seeked.samples.get(warmup..).unwrap_or(&[]);
    let refs = ref_tail.get(warmup..).unwrap_or(&[]);

    let n = tgt.len().min(refs.len());

    Ok(SeekComparison {
        required_frame: seeked.required_frame,
        compared_frames: (n / channels) as u64,
        target_frames: (seeked.samples.len() / channels) as u64,
        reference_frames: (ref_tail.len() / ref_channels.max(1)) as u64,
        snr_db: snr_db(&refs[..n], &tgt[..n]),
    })
}
