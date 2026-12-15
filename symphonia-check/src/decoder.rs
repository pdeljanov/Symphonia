// Symphonia Check Tool
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use symphonia::core::audio::GenericAudioBufferRef;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::{Error, Result, unsupported_error};
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use log::warn;

#[derive(Default)]
pub struct FlushStats {
    pub n_packets: u64,
    pub n_samples: u64,
}

pub struct DecoderInstance {
    pub format: Box<dyn FormatReader>,
    pub decoder: Box<dyn AudioDecoder>,
    pub track_id: u32,
    pub dec_opts: AudioDecoderOptions,
}

impl DecoderInstance {
    pub fn try_open(
        mss: MediaSourceStream<'static>,
        fmt_opts: FormatOptions,
        dec_opts: AudioDecoderOptions,
    ) -> Result<DecoderInstance> {
        // Use the default options for metadata and format readers, and the decoder.
        let meta_opts: MetadataOptions = Default::default();

        let hint = Hint::new();

        let format = symphonia::default::get_probe().probe(&hint, mss, fmt_opts, meta_opts)?;

        let track = match format.default_track(TrackType::Audio) {
            Some(t) => t,
            None => return unsupported_error("only audio tracks are supported"),
        };

        let codec_params = match &track.codec_params {
            Some(CodecParameters::Audio(params)) => params,
            _ => return unsupported_error("only audio tracks are supported"),
        };

        let decoder =
            symphonia::default::get_codecs().make_audio_decoder(codec_params, &dec_opts)?;

        let track_id = track.id;

        Ok(DecoderInstance { format, decoder, track_id, dec_opts })
    }

    /// Recreate the decoder from the track of the format reader, after the reader signalled that
    /// the tracks changed (e.g., the next link of a chained Ogg stream).
    fn reset_decoder(&mut self) -> Result<()> {
        let track = match self.format.default_track(TrackType::Audio) {
            Some(t) => t,
            None => return unsupported_error("only audio tracks are supported"),
        };

        let codec_params = match &track.codec_params {
            Some(CodecParameters::Audio(params)) => params,
            _ => return unsupported_error("only audio tracks are supported"),
        };

        self.decoder =
            symphonia::default::get_codecs().make_audio_decoder(codec_params, &self.dec_opts)?;
        self.track_id = track.id;

        Ok(())
    }

    pub fn samples_per_frame(&self) -> Option<u64> {
        self.decoder.codec_params().channels.as_ref().map(|ch| ch.count() as u64)
    }

    pub fn next_audio_buf(
        &mut self,
        keep_going: bool,
    ) -> Result<Option<GenericAudioBufferRef<'_>>> {
        loop {
            // Get the next packet.
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(None),
                Err(Error::ResetRequired) => {
                    self.reset_decoder()?;
                    continue;
                }
                Err(Error::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                    // WavReader will always return an UnexpectedEof when it ends because the
                    // reference decoder is piping the decoded audio and cannot write out the
                    // actual length of the media. Treat UnexpectedEof as the end of the stream.
                    return Ok(None);
                }
                Err(err) => return Err(err),
            };

            // Skip packets that do not belong to the track being decoded.
            if packet.track_id != self.track_id {
                continue;
            }

            // Decode the packet, ignoring decode errors if `keep_going` is true.
            match self.decoder.decode(&packet) {
                Ok(_) => break,
                Err(Error::DecodeError(err)) if keep_going => warn!("{err}"),
                Err(err) => return Err(err),
            }
        }

        Ok(Some(self.decoder.last_decoded()))
    }

    pub fn flush(&mut self, keep_going: bool) -> Result<FlushStats> {
        let mut stats: FlushStats = Default::default();

        while let Some(buf) = self.next_audio_buf(keep_going)? {
            stats.n_packets += 1;
            stats.n_samples += buf.samples_interleaved() as u64;
        }

        Ok(stats)
    }
}

/// Decodes the whole stream into interleaved samples, returning them with the channel count.
pub fn decode_all(inst: &mut DecoderInstance) -> Result<(Vec<f32>, usize)> {
    let mut samples = Vec::new();
    let mut chunk = Vec::new();
    let mut channels = 0;

    while let Some(buf) = inst.next_audio_buf(true)? {
        channels = buf.spec().channels().count();
        buf.copy_to_vec_interleaved(&mut chunk);
        samples.extend_from_slice(&chunk);
    }

    Ok((samples, channels))
}
