// Symphonia Check Tool
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The `--report` mode: a single JSON object describing a file, how well Symphonia decodes it
//! compared to a reference, how fast, and how well it seeks.

use std::path::Path;
use std::time::Instant;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::decoder::decode_all;
use crate::json::{JsonObject, json_array};
use crate::{
    REPORT_SEEK_PERCENTAGES, REPORT_TIMING_RUNS, TestOptions, TestResult, energy_ratio_db,
    open_reference, open_target, run_test, seek,
};

const OUTCOME_COMPARED: &str = "compared";
const OUTCOME_UNSUPPORTED: &str = "unsupported";
const OUTCOME_ERROR: &str = "error";

fn error_outcome(err: &Error) -> &'static str {
    match err {
        Error::Unsupported(_) => OUTCOME_UNSUPPORTED,
        _ => OUTCOME_ERROR,
    }
}

fn probe(path: &Path) -> Result<Box<dyn FormatReader>, Error> {
    let mss = MediaSourceStream::new(Box::new(std::fs::File::open(path)?), Default::default());
    symphonia::default::get_probe().probe(
        &Hint::new(),
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )
}

/// Adds the container and stream parameters as Symphonia reads them.
fn describe(obj: &mut JsonObject, format: &mut Box<dyn FormatReader>) -> Option<f64> {
    obj.string("format", format.format_info().short_name);

    let tags = format.metadata().current().map_or(0, |rev| rev.media.tags.len());
    obj.uint("tags", tags as u64);

    let mut duration = None;

    if let Some(track) = format.default_track(TrackType::Audio) {
        obj.uint("tracks", format.tracks().len() as u64);
        obj.opt_uint("track_frames", track.num_frames);
        obj.opt_uint("delay", track.delay.map(u64::from));
        obj.opt_uint("padding", track.padding.map(u64::from));

        if let Some(CodecParameters::Audio(params)) = &track.codec_params {
            let name = symphonia::default::get_codecs()
                .get_audio_decoder(params.codec)
                .map(|dec| dec.codec.info.short_name);
            obj.raw("codec", name.map_or_else(|| "null".into(), |n| format!("\"{n}\"")));
            obj.opt_uint("sample_rate", params.sample_rate.map(u64::from));
            obj.opt_uint("channels", params.channels.as_ref().map(|c| c.count() as u64));
            obj.opt_uint("bits_per_sample", params.bits_per_sample.map(u64::from));

            duration =
                track.num_frames.zip(params.sample_rate).map(|(n, r)| n as f64 / f64::from(r));
        }
    }

    duration
}

fn time_decode(path: &Path, gapless: bool) -> Result<(f64, u64), Error> {
    let mut best = f64::INFINITY;
    let mut frames = 0;

    for _ in 0..REPORT_TIMING_RUNS {
        let mut inst = open_target(path, gapless)?;
        let start = Instant::now();
        let flushed = inst.flush(true)?;
        best = best.min(start.elapsed().as_secs_f64());
        frames = flushed.n_samples / inst.samples_per_frame().unwrap_or(1).max(1);
    }

    Ok((best, frames))
}

pub fn run_report(path: &Path, opts: &TestOptions, ref_name: &str) {
    let mut obj = JsonObject::new();
    obj.string("path", &path.to_string_lossy());
    obj.string("reference", ref_name);
    obj.raw("gapless", opts.gapless.to_string());

    let mut duration = match probe(path) {
        Ok(mut format) => describe(&mut obj, &mut format),
        Err(err) => {
            obj.string("outcome", error_outcome(&err)).string("error", &err.to_string());
            println!("{}", obj.build());
            return;
        }
    };

    let mut result = TestResult::default();

    if let Err(err) = run_test(path, opts, &mut result) {
        obj.string("outcome", error_outcome(&err)).string("error", &err.to_string());
        println!("{}", obj.build());
        return;
    }

    obj.string("outcome", OUTCOME_COMPARED);
    obj.uint("frames", result.n_frames);
    obj.uint("samples", result.n_samples);
    obj.uint("failed_samples", result.n_failed_samples);
    obj.uint("target_unchecked_samples", result.tgt_unchecked_samples);
    obj.uint("reference_unchecked_samples", result.ref_unchecked_samples);
    obj.float("max_delta", f64::from(result.abs_max_delta));
    obj.float("snr_db", energy_ratio_db(result.signal_energy, result.error_energy));

    if let Ok((secs, frames)) = time_decode(path, opts.gapless) {
        obj.float("decode_seconds", secs);
        obj.uint("decoded_frames", frames);
    }

    let rate = obj_rate(path, opts.gapless);
    if duration.is_none() {
        duration = rate.map(|rate| result.n_frames as f64 / rate);
    }

    obj.raw("seeks", seek_reports(path, opts, duration));
    println!("{}", obj.build());
}

fn obj_rate(path: &Path, gapless: bool) -> Option<f64> {
    let inst = open_target(path, gapless).ok()?;
    inst.decoder.codec_params().sample_rate.map(f64::from)
}

fn seek_reports(path: &Path, opts: &TestOptions, duration: Option<f64>) -> String {
    let Some(duration) = duration.filter(|d| *d > 0.0)
    else {
        return json_array(Vec::new());
    };

    let reference = open_reference(path, opts).and_then(|(_proc, mut inst)| decode_all(&mut inst));

    let mut items = Vec::new();

    for percent in REPORT_SEEK_PERCENTAGES {
        let mut item = JsonObject::new();
        item.uint("percent", u64::from(percent));

        let time = duration * f64::from(percent) / 100.0;

        match &reference {
            Err(err) => {
                item.string("error", &err.to_string());
            }
            Ok((samples, channels)) => {
                match seek::compare_seek(path, time, opts.gapless, samples, *channels) {
                    Ok(cmp) => {
                        item.uint("required_frame", cmp.required_frame.max(0) as u64)
                            .uint("compared_frames", cmp.compared_frames)
                            .uint("target_frames", cmp.target_frames)
                            .uint("reference_frames", cmp.reference_frames)
                            .float("snr_db", cmp.snr_db);
                    }
                    Err(err) => {
                        item.string("error", &err.to_string());
                    }
                }
            }
        }

        items.push(item.build());
    }

    json_array(items)
}
