// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![warn(rust_2018_idioms)]
#![forbid(unsafe_code)]
// The following lints are allowed in all Symphonia crates. Please see clippy.toml for their
// justification.
#![allow(clippy::comparison_chain)]
#![allow(clippy::excessive_precision)]
#![allow(clippy::identity_op)]
#![allow(clippy::manual_range_contains)]

use symphonia_core::codecs::CodecInfo;
use symphonia_core::codecs::registry::{RegisterableAudioDecoder, SupportedAudioCodec};
use symphonia_core::support_audio_codec;

use symphonia_core::audio::{
    AsGenericAudioBufferRef, Audio, AudioBuffer, AudioMut, AudioSpec, GenericAudioBufferRef,
};
use symphonia_core::codecs::audio::well_known::{
    CODEC_ID_ADPCM_IMA_QT, CODEC_ID_ADPCM_IMA_WAV, CODEC_ID_ADPCM_MS,
};
use symphonia_core::codecs::audio::{AudioCodecId, AudioCodecParameters, AudioDecoderOptions};
use symphonia_core::codecs::audio::{AudioDecoder, FinalizeResult};
use symphonia_core::errors::{Result, decode_error, unsupported_error};
use symphonia_core::io::ReadBytes;
use symphonia_core::packet::PacketRef;

mod codec_ima_qt;
mod codec_ima_wav;
mod codec_ms;
mod common;
mod common_ima;

fn is_supported_adpcm_codec(codec_id: AudioCodecId) -> bool {
    matches!(codec_id, CODEC_ID_ADPCM_MS | CODEC_ID_ADPCM_IMA_WAV | CODEC_ID_ADPCM_IMA_QT)
}

enum InnerDecoder {
    AdpcmMs,
    AdpcmIma,
    AdpcmImaQT,
}

impl InnerDecoder {
    fn decode_mono_fn<B: ReadBytes>(&self) -> impl Fn(&mut B, &mut [i32], usize) -> Result<()> {
        match *self {
            InnerDecoder::AdpcmMs => codec_ms::decode_mono,
            InnerDecoder::AdpcmIma => codec_ima_wav::decode_mono,
            InnerDecoder::AdpcmImaQT => codec_ima_qt::decode_mono,
        }
    }

    fn decode_stereo_fn<B: ReadBytes>(
        &self,
    ) -> impl Fn(&mut B, [&mut [i32]; 2], usize) -> Result<()> {
        match *self {
            InnerDecoder::AdpcmMs => codec_ms::decode_stereo,
            InnerDecoder::AdpcmIma => codec_ima_wav::decode_stereo,
            InnerDecoder::AdpcmImaQT => codec_ima_qt::decode_stereo,
        }
    }
}

/// Adaptive Differential Pulse Code Modulation (ADPCM) decoder.
pub struct AdpcmDecoder {
    params: AudioCodecParameters,
    inner_decoder: InnerDecoder,
    buf: AudioBuffer<i32>,
}

impl AdpcmDecoder {
    pub fn try_new(params: &AudioCodecParameters, _opts: &AudioDecoderOptions) -> Result<Self> {
        // This decoder only supports certain ADPCM codecs.
        if !is_supported_adpcm_codec(params.codec) {
            return unsupported_error("adpcm: invalid codec");
        }

        let frames = match params.max_frames_per_packet.and_then(|v| usize::try_from(v).ok()) {
            Some(frames) => frames,
            _ => return unsupported_error("adpcm: maximum frames per packet is required"),
        };

        let frames_per_block = match params.frames_per_block.and_then(|v| usize::try_from(v).ok()) {
            Some(v) if v > 0 => v,
            _ => return unsupported_error("adpcm: valid frames per block is required"),
        };

        if frames < frames_per_block {
            return unsupported_error(
                "adpcm: maximum frames per packet must be at least frames per block",
            );
        }

        let rate = match params.sample_rate {
            Some(rate) => rate,
            _ => return unsupported_error("adpcm: sample rate is required"),
        };

        let spec = if let Some(channels) = &params.channels {
            if channels.count() == 0 || channels.count() > 2 {
                return unsupported_error("adpcm: 1 or 2 channels are supported");
            }

            AudioSpec::new(rate, channels.clone())
        }
        else {
            return unsupported_error("adpcm: channels or channel_layout is required");
        };

        let channel_count = spec.channels().count();
        let inner_decoder = match params.codec {
            CODEC_ID_ADPCM_MS => {
                if frames_per_block < 2 || (channel_count == 1 && frames_per_block % 2 != 0) {
                    return unsupported_error("adpcm (ms): invalid frames per block");
                }
                InnerDecoder::AdpcmMs
            }
            CODEC_ID_ADPCM_IMA_WAV => {
                if (channel_count == 1 && (frames_per_block - 1) % 2 != 0)
                    || (channel_count == 2 && (frames_per_block - 1) % 8 != 0)
                {
                    return unsupported_error("adpcm (ima): invalid frames per block");
                }
                InnerDecoder::AdpcmIma
            }
            CODEC_ID_ADPCM_IMA_QT => {
                if frames_per_block != 64 {
                    return unsupported_error("adpcm (ima qt): frames per block must be 64");
                }
                InnerDecoder::AdpcmImaQT
            }
            _ => return unsupported_error("adpcm: codec is unsupported"),
        };

        Ok(AdpcmDecoder {
            params: params.clone(),
            inner_decoder,
            buf: AudioBuffer::new(spec, frames),
        })
    }

    fn decode_inner(&mut self, packet: &PacketRef<'_>) -> Result<()> {
        let mut stream = packet.as_buf_reader();

        let frames_per_block = match self.params.frames_per_block.and_then(|v| usize::try_from(v).ok())
        {
            Some(v) if v > 0 => v,
            _ => return decode_error("adpcm: invalid frames_per_block"),
        };

        let Ok(block_dur) = usize::try_from(packet.block_dur().get()) else {
            return decode_error("adpcm: packet duration overflow");
        };

        let block_count = block_dur / frames_per_block;
        let Some(total_frames) = block_count.checked_mul(frames_per_block) else {
            return decode_error("adpcm: decoded frame count overflow");
        };

        if total_frames > self.buf.capacity() {
            return decode_error("adpcm: packet exceeds maximum frames per packet");
        }

        self.buf.clear();
        self.buf.render_uninit(Some(total_frames));

        let channel_count = self.buf.spec().channels().count();
        match channel_count {
            1 => {
                let buffer = match self.buf.plane_mut(0) {
                    Some(b) => b,
                    None => return decode_error("adpcm: missing audio plane 0"),
                };
                let decode_mono = self.inner_decoder.decode_mono_fn();
                for block_id in 0..block_count {
                    let offset = frames_per_block * block_id;
                    let buffer_range = offset..(offset + frames_per_block);
                    let buffer = &mut buffer[buffer_range];
                    decode_mono(&mut stream, buffer, frames_per_block)?;
                }
            }
            2 => {
                let buffers = match self.buf.plane_pair_mut(0, 1) {
                    Some(b) => b,
                    None => return decode_error("adpcm: missing audio planes 0 and 1"),
                };
                let decode_stereo = self.inner_decoder.decode_stereo_fn();
                for block_id in 0..block_count {
                    let offset = frames_per_block * block_id;
                    let buffer_range = offset..(offset + frames_per_block);
                    let buffers =
                        [&mut buffers.0[buffer_range.clone()], &mut buffers.1[buffer_range]];
                    decode_stereo(&mut stream, buffers, frames_per_block)?;
                }
            }
            _ => unreachable!(),
        }

        Ok(())
    }
}

impl AudioDecoder for AdpcmDecoder {
    fn reset(&mut self) {
        // No state is stored between packets, therefore do nothing.
    }

    fn codec_info(&self) -> &CodecInfo {
        // Return the codec that's in-use.
        &Self::supported_codecs()
            .iter()
            .find(|desc| desc.id == self.params.codec)
            .expect("codec registered in supported_codecs")
            .info
    }

    fn codec_params(&self) -> &AudioCodecParameters {
        &self.params
    }

    fn decode_ref(&mut self, packet: &PacketRef<'_>) -> Result<GenericAudioBufferRef<'_>> {
        if let Err(e) = self.decode_inner(packet) {
            self.buf.clear();
            Err(e)
        }
        else {
            Ok(self.buf.as_generic_audio_buffer_ref())
        }
    }

    fn finalize(&mut self) -> FinalizeResult {
        Default::default()
    }

    fn last_decoded(&self) -> GenericAudioBufferRef<'_> {
        self.buf.as_generic_audio_buffer_ref()
    }
}

impl RegisterableAudioDecoder for AdpcmDecoder {
    fn try_registry_new(
        params: &AudioCodecParameters,
        opts: &AudioDecoderOptions,
    ) -> Result<Box<dyn AudioDecoder>>
    where
        Self: Sized,
    {
        Ok(Box::new(AdpcmDecoder::try_new(params, opts)?))
    }

    fn supported_codecs() -> &'static [SupportedAudioCodec] {
        &[
            support_audio_codec!(CODEC_ID_ADPCM_MS, "adpcm_ms", "Microsoft ADPCM"),
            support_audio_codec!(CODEC_ID_ADPCM_IMA_WAV, "adpcm_ima_wav", "ADPCM IMA WAV"),
            support_audio_codec!(CODEC_ID_ADPCM_IMA_QT, "adpcm_ima_qt", "ADPCM IMA QT"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use symphonia_core::audio::layouts;
    use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
    use symphonia_core::packet::Packet;
    use symphonia_core::units::{Duration, Timestamp};

    use super::*;

    fn mono_params(
        codec: AudioCodecId,
        frames_per_block: u64,
        max_frames_per_packet: u64,
    ) -> AudioCodecParameters {
        let mut params = AudioCodecParameters::new();
        params
            .for_codec(codec)
            .with_sample_rate(44100)
            .with_channels(layouts::CHANNEL_LAYOUT_MONO)
            .with_frames_per_block(frames_per_block)
            .with_max_frames_per_packet(max_frames_per_packet);
        params
    }

    #[test]
    fn test_adpcm_rejects_short_frames_per_block() {
        let opts = AudioDecoderOptions::default();

        assert!(AdpcmDecoder::try_new(&mono_params(CODEC_ID_ADPCM_MS, 1, 16), &opts).is_err());
        assert!(AdpcmDecoder::try_new(&mono_params(CODEC_ID_ADPCM_MS, 3, 16), &opts).is_err());
        assert!(
            AdpcmDecoder::try_new(&mono_params(CODEC_ID_ADPCM_IMA_QT, 32, 64), &opts).is_err()
        );
        assert!(
            AdpcmDecoder::try_new(&mono_params(CODEC_ID_ADPCM_IMA_QT, 128, 128), &opts).is_err()
        );
        assert!(
            AdpcmDecoder::try_new(&mono_params(CODEC_ID_ADPCM_IMA_WAV, 2, 16), &opts).is_err()
        );
        assert!(
            AdpcmDecoder::try_new(&mono_params(CODEC_ID_ADPCM_MS, 16, 8), &opts).is_err()
        );
    }

    #[test]
    fn test_adpcm_rejects_oversized_packet_duration() {
        let opts = AudioDecoderOptions::default();
        let params = mono_params(CODEC_ID_ADPCM_MS, 4, 4);
        let mut dec = AdpcmDecoder::try_new(&params, &opts).expect("valid params");

        let pkt =
            Packet::new(0, Timestamp::new(0), Duration::new(16), vec![0u8; 64].into_boxed_slice());
        assert!(dec.decode_ref(&pkt.as_packet_ref()).is_err());
    }

    #[test]
    fn test_adpcm_ms_delta_saturation_no_overflow() {
        let opts = AudioDecoderOptions::default();
        let params = mono_params(CODEC_ID_ADPCM_MS, 64, 64);
        let mut dec = AdpcmDecoder::try_new(&params, &opts).expect("valid params");

        // 7-byte MS ADPCM mono preamble with large initial delta (0x7fff), followed by repeated
        // 0x88 nibbles (-8 -> adaptation factor 768/256 = 3x per nibble).
        let mut data = vec![0u8, 0xff, 0x7f, 0, 0, 0, 0];
        data.extend(std::iter::repeat_n(0x88u8, 31));
        let pkt = Packet::new(0, Timestamp::new(0), Duration::new(64), data.into_boxed_slice());
        assert!(dec.decode_ref(&pkt.as_packet_ref()).is_ok());
    }
}
