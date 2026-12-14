// Symphonia Check Tool
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use symphonia::core::errors::Result;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Ffmpeg,
    Flac,
    Mpg123,
    Oggdec,
}

impl RefKind {
    pub const fn name(self) -> &'static str {
        match self {
            RefKind::Ffmpeg => "ffmpeg",
            RefKind::Flac => "flac",
            RefKind::Mpg123 => "mpg123",
            RefKind::Oggdec => "oggdec",
        }
    }

    pub fn decoder(self) -> RefDecoder {
        match self {
            RefKind::Ffmpeg => RefDecoder::Ffmpeg,
            RefKind::Flac => RefDecoder::Flac,
            RefKind::Mpg123 => RefDecoder::Mpg123,
            RefKind::Oggdec => RefDecoder::Oggdec,
        }
    }
}

impl clap::ValueEnum for RefKind {
    fn value_variants<'a>() -> &'a [Self] {
        &[RefKind::Ffmpeg, RefKind::Flac, RefKind::Mpg123, RefKind::Oggdec]
    }

    fn to_possible_value(&self) -> Option<clap::builder::PossibleValue> {
        Some(clap::builder::PossibleValue::new(self.name()))
    }
}

/// The name of the reference in a report when a pre-decoded file is the reference.
pub const REF_NAME_WAV: &str = "wav";

#[derive(Clone, Default)]
pub enum RefDecoder {
    #[default]
    Ffmpeg,
    /// A pre-decoded WAVE file.
    Wav(PathBuf),
    Flac,
    Mpg123,
    Oggdec,
}

fn build_ffmpeg_command(path: &Path, gapless: bool) -> Command {
    let mut cmd = Command::new("ffmpeg");

    // Gapless argument must come before everything else.
    if !gapless {
        cmd.arg("-flags2").arg("skip_manual");
    }

    cmd.arg("-nostats") // Quiet command.
        .arg("-hide_banner")
        .arg("-i") // Input path.
        .arg(path)
        .arg("-map") // Select the first audio track.
        .arg("0:a:0")
        .arg("-c:a") // Encode audio to pcm_s32le.
        .arg("pcm_f32le")
        .arg("-f") // Output in WAVE format.
        .arg("wav")
        .arg("-") // Pipe output to stdout.
        .stdout(Stdio::piped())
        .stderr(Stdio::null()); // Pipe errors to null.

    cmd
}

fn build_cat_command(path: &Path) -> Command {
    let mut cmd = Command::new("cat");
    cmd.arg(path).stdout(Stdio::piped()).stderr(Stdio::null());
    cmd
}

fn build_flac_command(path: &Path) -> Command {
    let mut cmd = Command::new("flac");

    cmd.arg("--stdout").arg("-d").arg(path).stdout(Stdio::piped()).stderr(Stdio::null());

    cmd
}

fn build_mpg123_command(path: &Path, gapless: bool) -> Command {
    let mut cmd = Command::new("mpg123");

    if !gapless {
        cmd.arg("--no-gapless");
    }

    cmd.arg("--wav").arg("-").arg("--float").arg(path).stdout(Stdio::piped()).stderr(Stdio::null());

    cmd
}

fn build_oggdec_command(path: &Path) -> Command {
    let mut cmd = Command::new("oggdec");
    cmd.arg(path).arg("-o").arg("-").stdout(Stdio::piped()).stderr(Stdio::null());
    cmd
}

pub struct RefProcess {
    pub child: std::process::Child,
}

impl RefProcess {
    pub fn try_spawn(decoder: RefDecoder, gapless: bool, path: &Path) -> Result<RefProcess> {
        let mut cmd = match decoder {
            RefDecoder::Ffmpeg => build_ffmpeg_command(path, gapless),
            RefDecoder::Wav(wav) => build_cat_command(&wav),
            RefDecoder::Flac => build_flac_command(path),
            RefDecoder::Mpg123 => build_mpg123_command(path, gapless),
            RefDecoder::Oggdec => build_oggdec_command(path),
        };

        let child = cmd.spawn()?;
        Ok(RefProcess { child })
    }
}
