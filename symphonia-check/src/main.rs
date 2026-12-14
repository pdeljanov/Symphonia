// Symphonia Check Tool
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![warn(rust_2018_idioms)]
#![forbid(unsafe_code)]
// Justification: Fields on DecoderOptions and FormatOptions may change at any time, but
// symphonia-check doesn't want to be updated every time those fields change, therefore always fill
// in the remaining fields with default values.
#![allow(clippy::needless_update)]

mod decoder;
mod json;
mod reference;
mod report;
mod seek;

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::{Result, unsupported_error};
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};

use clap::{Arg, ArgAction};

use decoder::DecoderInstance;
use reference::{REF_NAME_WAV, RefDecoder, RefKind, RefProcess};

/// The positions, as a percentage of the duration, that are seeked to in a report.
const REPORT_SEEK_PERCENTAGES: [u32; 3] = [25, 50, 90];

/// The number of times a decode is timed in a report. The fastest run is reported.
const REPORT_TIMING_RUNS: usize = 3;

// The absolute maximum allowable sample delta for a fully compliant MP3 decoder as specified by the
// ISO. Around 2^-14 (-84.2dB).
// const ABS_MAX_ALLOWABLE_SAMPLE_DELTA_MP3: f32 = 0.00006104;

#[derive(Default)]
struct TestOptions {
    ref_decoder: RefDecoder,
    is_quiet: bool,
    is_per_sample: bool,
    stop_after_fail: bool,
    keep_going: bool,
    gapless: bool,
    tolerance: f32,
    dump: Option<PathBuf>,
}

#[derive(Default)]
struct TestResult {
    n_frames: u64,
    n_samples: u64,
    n_failed_samples: u64,
    n_packets: u64,
    n_failed_packets: u64,
    abs_max_delta: f32,
    signal_energy: f64,
    error_energy: f64,
    tgt_unchecked_samples: u64,
    ref_unchecked_samples: u64,
}

fn run_check(
    ref_inst: &mut DecoderInstance,
    tgt_inst: &mut DecoderInstance,
    opts: &TestOptions,
    acct: &mut TestResult,
) -> Result<()> {
    // Reference
    let mut ref_sample_buf: Vec<f32> = Default::default();
    let mut ref_sample_cnt = 0;
    let mut ref_sample_pos = 0;

    // Target
    let mut tgt_sample_buf: Vec<f32> = Default::default();
    let mut tgt_sample_cnt = 0;
    let mut tgt_sample_pos = 0;

    // The target's output channels may only be known once the first packet has been decoded (e.g.,
    // an implicit parametric stereo upmix), so verify the samples/frame match after that.
    let mut samples_per_frame: u64;
    let ref_samples_per_frame = ref_inst.samples_per_frame().unwrap_or(1);
    let mut verified_samples_per_frame = false;

    let mut dump =
        opts.dump.as_ref().map(std::fs::File::create).transpose()?.map(std::io::BufWriter::new);

    let early_fail = 'outer: loop {
        // Decode the next target audio buffer and copy it to the target sample buffer.
        match tgt_inst.next_audio_buf(opts.keep_going)? {
            Some(buf) => {
                samples_per_frame = buf.spec().channels().count() as u64;
                buf.copy_to_vec_interleaved(&mut tgt_sample_buf)
            }
            None => break 'outer false,
        };

        // Samples/frame must match for both decoders.
        if !verified_samples_per_frame {
            if samples_per_frame != ref_samples_per_frame {
                return unsupported_error(
                    "target and reference decoder samples per frame mismatch",
                );
            }
            verified_samples_per_frame = true;
        }

        if let Some(dump) = dump.as_mut() {
            for sample in &tgt_sample_buf {
                dump.write_all(&sample.to_le_bytes())?;
            }
        }

        tgt_sample_cnt = tgt_sample_buf.len();
        tgt_sample_pos = 0;

        // The number of frames previously read & compared.
        let frame_num_base = acct.n_frames;

        // The number of failed samples in the target packet.
        let mut n_failed_pkt_samples = 0;

        while tgt_sample_pos < tgt_sample_cnt {
            // Need to read a decode a new reference buffer.
            if ref_sample_pos == ref_sample_cnt {
                // Get the next reference audio buffer and copy it to the reference sample buffer.
                match ref_inst.next_audio_buf(true)? {
                    Some(buf) => buf.copy_to_vec_interleaved(&mut ref_sample_buf),
                    None => break 'outer false,
                }

                ref_sample_cnt = ref_sample_buf.len();
                ref_sample_pos = 0;
            }

            // Get a slice of the remaining samples in the reference and target sample buffers.
            let ref_samples = &ref_sample_buf[ref_sample_pos..];
            let tgt_samples = &tgt_sample_buf[tgt_sample_pos..];

            // The number of samples that can be compared given the current length of the reference
            // and target sample buffers.
            let n_test_samples = std::cmp::min(ref_samples.len(), tgt_samples.len());

            // Perform the comparison.
            for (&t, &r) in tgt_samples[..n_test_samples].iter().zip(&ref_samples[..n_test_samples])
            {
                // Clamp the reference and target samples between [-1.0, 1.0] and find the
                // difference.
                let delta = t.clamp(-1.0, 1.0) - r.clamp(-1.0, 1.0);

                if delta.abs() > opts.tolerance {
                    // Print per-sample or per-packet failure nessage based on selected options.
                    if !opts.is_quiet && (opts.is_per_sample || n_failed_pkt_samples == 0) {
                        println!(
                            "[FAIL] packet={:>8}, frame={:>10} ({:>4}), plane={:>3}, dec={:+.8}, ref={:+.8} ({:+.8})",
                            acct.n_packets,
                            acct.n_frames,
                            acct.n_frames - frame_num_base,
                            acct.n_samples % samples_per_frame,
                            t,
                            r,
                            r - t
                        );
                    }

                    n_failed_pkt_samples += 1;
                }

                acct.abs_max_delta = acct.abs_max_delta.max(delta.abs());
                acct.signal_energy += f64::from(r.clamp(-1.0, 1.0)).powi(2);
                acct.error_energy += f64::from(delta).powi(2);
                acct.n_samples += 1;

                if acct.n_samples % samples_per_frame == 0 {
                    acct.n_frames += 1;
                }
            }

            // Update position in reference and target buffers.
            ref_sample_pos += n_test_samples;
            tgt_sample_pos += n_test_samples;
        }

        acct.n_failed_samples += n_failed_pkt_samples;
        acct.n_failed_packets += u64::from(n_failed_pkt_samples > 0);
        acct.n_packets += 1;

        if opts.stop_after_fail && acct.n_failed_packets > 0 {
            break true;
        }
    };

    // Count how many samples were remaining for both the target and references if the loop did not
    // break out early due to a failed sample.
    if !early_fail {
        let tgt_stats = tgt_inst.flush(true)?;
        let ref_stats = ref_inst.flush(true)?;

        acct.n_packets += tgt_stats.n_packets;
        acct.tgt_unchecked_samples = (tgt_sample_cnt - tgt_sample_pos) as u64 + tgt_stats.n_samples;
        acct.ref_unchecked_samples = (ref_sample_cnt - ref_sample_pos) as u64 + ref_stats.n_samples;
    }

    Ok(())
}
/// Starts the reference decoder and opens its output as an audio stream.
fn open_reference(path: &Path, opts: &TestOptions) -> Result<(RefProcess, DecoderInstance)> {
    let mut ref_process = RefProcess::try_spawn(opts.ref_decoder.clone(), opts.gapless, path)?;

    let ref_ms = Box::new(ReadOnlySource::new(match ref_process.child.stdout.take() {
        Some(s) => s,
        None => return unsupported_error("reference decoder has no stdout"),
    }));
    let ref_mss = MediaSourceStream::new(ref_ms, Default::default());

    let ref_inst = DecoderInstance::try_open(ref_mss, Default::default(), Default::default())?;

    Ok((ref_process, ref_inst))
}

fn open_target(path: &Path, gapless: bool) -> Result<DecoderInstance> {
    let tgt_mss = MediaSourceStream::new(Box::new(File::open(path)?), Default::default());
    let tgt_dec_opts = AudioDecoderOptions::default().gapless(gapless);

    DecoderInstance::try_open(tgt_mss, Default::default(), tgt_dec_opts)
}

fn run_test(path: &Path, opts: &TestOptions, result: &mut TestResult) -> Result<()> {
    let (_ref_process, mut ref_inst) = open_reference(path, opts)?;
    let mut tgt_inst = open_target(path, opts.gapless)?;

    run_check(&mut ref_inst, &mut tgt_inst, opts, result)
}

/// The signal to noise ratio in dB of a decode against a reference. Infinite if they are equal.
fn snr_db(reference: &[f32], target: &[f32]) -> f64 {
    let mut signal = 0.0;
    let mut error = 0.0;

    for (&r, &t) in reference.iter().zip(target) {
        let r = f64::from(r.clamp(-1.0, 1.0));
        signal += r * r;
        error += (f64::from(t.clamp(-1.0, 1.0)) - r).powi(2);
    }

    energy_ratio_db(signal, error)
}

fn energy_ratio_db(signal: f64, error: f64) -> f64 {
    if error == 0.0 {
        f64::INFINITY
    }
    else if signal == 0.0 {
        f64::NEG_INFINITY
    }
    else {
        10.0 * (signal / error).log10()
    }
}

/// Seeks to a time, then writes the audio from the seeked-to frame as interleaved f32le samples.
fn run_seek_dump(path: &Path, time: f64, dump: &Path, gapless: bool) -> Result<()> {
    let seeked = seek::seek_and_decode(path, time, gapless)?;

    let mut out = std::io::BufWriter::new(File::create(dump)?);
    for sample in &seeked.samples {
        out.write_all(&sample.to_le_bytes())?;
    }

    println!(
        "required_ts={} actual_ts={} channels={}",
        seeked.required_frame, seeked.actual_ts, seeked.channels
    );

    Ok(())
}

fn main() {
    pretty_env_logger::init();

    let matches = clap::Command::new("Symphonia Check")
        .version("1.0")
        .author("Philip Deljanov <philip.deljanov@gmail.com>")
        .about("Check Symphonia output with a reference decoding")
        .arg(
            Arg::new("samples")
                .long("samples")
                .action(ArgAction::SetTrue)
                .help("Print failures per sample"),
        )
        .arg(
            Arg::new("stop-after-fail")
                .long("first-fail")
                .short('f')
                .action(ArgAction::SetTrue)
                .help("Stop testing after the first failed packet"),
        )
        .arg(
            Arg::new("quiet")
                .long("quiet")
                .short('q')
                .action(ArgAction::SetTrue)
                .help("Only print test results"),
        )
        .arg(
            Arg::new("keep-going")
                .long("keep-going")
                .action(ArgAction::SetTrue)
                .help("Continue after a decode error (may cause many failures)"),
        )
        .arg(
            Arg::new("decoder")
                .long("ref")
                .value_parser(clap::value_parser!(RefKind))
                .default_value(RefKind::Ffmpeg.name())
                .help("Specify a particular decoder to be used as the reference"),
        )
        .arg(
            Arg::new("ref-wav")
                .long("ref-wav")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Use a pre-decoded WAVE file as the reference instead of a decoder"),
        )
        .arg(
            Arg::new("dump")
                .long("dump")
                .value_parser(clap::value_parser!(PathBuf))
                .help("Write the target's decoded audio as interleaved f32le samples to a file"),
        )
        .arg(
            Arg::new("seek")
                .long("seek")
                .value_parser(clap::value_parser!(f64))
                .requires("dump")
                .help("Seek to a time in seconds and dump the audio from there (no comparison)"),
        )
        .arg(
            Arg::new("tolerance")
                .long("tolerance")
                .value_parser(clap::value_parser!(f32))
                .default_value("0.00001")
                .help("The absolute maximum allowable sample delta"),
        )
        .arg(
            Arg::new("report")
                .long("report")
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["seek", "dump"])
                .help("Print one machine-readable JSON object describing the file and the checks"),
        )
        .arg(
            Arg::new("no-gapless")
                .long("no-gapless")
                .action(ArgAction::SetTrue)
                .help("Disable gapless decoding"),
        )
        .arg(
            Arg::new("INPUT")
                .help("The input file path")
                .value_parser(clap::value_parser!(PathBuf))
                .required(true)
                .index(1),
        )
        .get_matches();

    let path = matches.get_one::<PathBuf>("INPUT").expect("path is a required argument");

    let ref_kind = *matches.get_one::<RefKind>("decoder").expect("decoder has a default");

    let (ref_decoder, ref_name) = match matches.get_one::<PathBuf>("ref-wav") {
        Some(wav) => (RefDecoder::Wav(wav.clone()), REF_NAME_WAV),
        None => (ref_kind.decoder(), ref_kind.name()),
    };

    let opts = TestOptions {
        dump: matches.get_one::<PathBuf>("dump").cloned(),
        tolerance: *matches.get_one::<f32>("tolerance").expect("tolerance has a default"),
        ref_decoder,
        is_per_sample: matches.get_flag("samples"),
        is_quiet: matches.get_flag("quiet"),
        stop_after_fail: matches.get_flag("stop-after-fail"),
        keep_going: matches.get_flag("keep-going"),
        gapless: !matches.get_flag("no-gapless"),
        ..Default::default()
    };

    if matches.get_flag("report") {
        report::run_report(path, &opts, ref_name);
        return;
    }

    if let Some(&time) = matches.get_one::<f64>("seek") {
        let dump = opts.dump.as_ref().expect("dump is required by seek");

        if let Err(err) = run_seek_dump(path, time, dump, opts.gapless) {
            eprintln!("Seek test interrupted by error: {err}");
            std::process::exit(2);
        }

        return;
    }

    let mut res: TestResult = Default::default();

    println!("Input Path: {}", path.to_string_lossy());
    println!();

    if let Err(err) = run_test(path, &opts, &mut res) {
        eprintln!("Test interrupted by error: {err}");
        std::process::exit(2);
    };

    if !opts.is_quiet {
        println!();
    }

    println!("Test Results");
    println!("=================================================");
    println!();
    println!("  Failed/Total Packets: {:>12}/{:>12}", res.n_failed_packets, res.n_packets);
    println!("  Failed/Total Samples: {:>12}/{:>12}", res.n_failed_samples, res.n_samples);
    println!();
    println!("  Remaining Target Samples:          {:>12}", res.tgt_unchecked_samples);
    println!("  Remaining Reference Samples:       {:>12}", res.ref_unchecked_samples);
    println!();
    println!("  Absolute Maximum Sample Delta:       {:.8}", res.abs_max_delta);
    println!();

    let ret = if res.n_failed_samples == 0 {
        println!("PASS");
        0
    }
    else {
        println!("FAIL");
        1
    };
    println!();

    std::process::exit(ret);
}
