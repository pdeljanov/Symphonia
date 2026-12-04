// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// Previous Author: Kostya Shishkov <kostya.shiskov@gmail.com>
//
// This source file includes code originally written for the NihAV
// project. With the author's permission, it has been relicensed for,
// and ported to the Symphonia project.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use symphonia_core::audio::{
    AsGenericAudioBufferRef, AudioBuffer, AudioSpec, Channels, GenericAudioBufferRef, Position,
    layouts,
};
use symphonia_core::codecs::CodecInfo;
use symphonia_core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoderOptions};
use symphonia_core::codecs::audio::{AudioDecoder, FinalizeResult};
use symphonia_core::codecs::registry::{RegisterableAudioDecoder, SupportedAudioCodec};
use symphonia_core::errors::{Result, unsupported_error};
use symphonia_core::io::{BitReaderLtr, FiniteBitStream, ReadBitsLtr};
use symphonia_core::packet::PacketRef;
use symphonia_core::{codec_profile, support_audio_codec};

use symphonia_common::mpeg::audio::{AudioObjectType, AudioSpecificConfig};

mod codebooks;
mod common;
mod cpe;
mod dsp;
mod ics;
mod window;

use common::*;

/// A syntactic element of an AAC raw data block, and the speaker(s) it carries.
#[derive(Clone, Copy)]
enum Element {
    /// Single Channel Element (`ID_SCE`).
    Sce(Position),
    /// Channel Pair Element (`ID_CPE`), as (left, right).
    Cpe(Position, Position),
    /// Low Frequency Enhancement element (`ID_LFE`).
    Lfe(Position),
}

impl Element {
    /// Creates the decoder state for this element, writing into the planes of `channels`.
    fn new_decoder(self, channels: &Channels, sbinfo: GASubbandInfo) -> cpe::ChannelPair {
        let plane = |pos| {
            channels.get_canonical_index_for_positioned_channel(pos).expect("position is in layout")
        };

        match self {
            Element::Sce(pos) | Element::Lfe(pos) => {
                cpe::ChannelPair::new(false, plane(pos), sbinfo)
            }
            Element::Cpe(left, right) => {
                debug_assert_eq!(
                    plane(right),
                    plane(left) + 1,
                    "a channel pair synthesizes its right channel into plane `left + 1`"
                );
                cpe::ChannelPair::new(true, plane(left), sbinfo)
            }
        }
    }
}

/// Returns the element sequence of a predefined AAC channel layout, in bitstream order
/// (ISO/IEC 14496-3:2001, Table 1.11), or `None` if the layout is not supported.
fn predefined_elements(channels: &Channels) -> Option<&'static [Element]> {
    use Element::{Cpe, Lfe, Sce};
    use Position as P;

    let elements: &'static [Element] = match *channels {
        layouts::CHANNEL_LAYOUT_AAC_3P0 => {
            &[Sce(P::FRONT_CENTER), Cpe(P::FRONT_LEFT, P::FRONT_RIGHT)]
        }
        layouts::CHANNEL_LAYOUT_AAC_4P0 => &[
            Sce(P::FRONT_CENTER),
            Cpe(P::FRONT_LEFT, P::FRONT_RIGHT),
            Sce(P::REAR_CENTER),
        ],
        layouts::CHANNEL_LAYOUT_AAC_5P0 => &[
            Sce(P::FRONT_CENTER),
            Cpe(P::FRONT_LEFT, P::FRONT_RIGHT),
            Cpe(P::REAR_LEFT, P::REAR_RIGHT),
        ],
        layouts::CHANNEL_LAYOUT_AAC_5P1 => &[
            Sce(P::FRONT_CENTER),
            Cpe(P::FRONT_LEFT, P::FRONT_RIGHT),
            Cpe(P::REAR_LEFT, P::REAR_RIGHT),
            Lfe(P::LFE1),
        ],
        layouts::CHANNEL_LAYOUT_AAC_7P1 => &[
            Sce(P::FRONT_CENTER),
            Cpe(P::FRONT_LEFT_CENTER, P::FRONT_RIGHT_CENTER),
            Cpe(P::FRONT_LEFT, P::FRONT_RIGHT),
            Cpe(P::REAR_LEFT, P::REAR_RIGHT),
            Lfe(P::LFE1),
        ],
        _ => return None,
    };

    Some(elements)
}

/// How the decoder determines which elements to expect in each frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ElementLayout {
    /// The element sequence is fixed by the channel layout and allocated up front.
    Fixed,
    /// Two-channel streams may be coded as 1x CPE (stereo) or 2x SCE (dual mono), so the element
    /// sequence is learned from the first valid frame.
    Learned,
}

/// The number of channels carried by a syntactic element.
#[derive(Clone, Copy)]
enum ElementWidth {
    /// One channel (`ID_SCE` and `ID_LFE`).
    Single,
    /// Two channels (`ID_CPE`).
    Pair,
}

/// Advanced Audio Coding (AAC) decoder.
///
/// Implements a decoder for Advanced Audio Decoding Low-Complexity (AAC-LC) as defined in
/// ISO/IEC 13818-7 and ISO/IEC 14496-3.
pub struct AacDecoder {
    // info: NACodecInfoRef,
    asc: AudioSpecificConfig,
    num_channels: usize,
    layout: ElementLayout,
    /// Decoder state of each element, in bitstream order.
    elements: Vec<cpe::ChannelPair>,
    lcg: Lcg,
    dsp: dsp::Dsp,
    sbinfo: GASubbandInfo,
    params: AudioCodecParameters,
    buf: AudioBuffer<f32>,
}

impl AacDecoder {
    pub fn try_new(params: &AudioCodecParameters, _opts: &AudioDecoderOptions) -> Result<Self> {
        // This decoder only supports AAC.
        if params.codec != CODEC_ID_AAC {
            return unsupported_error("aac: invalid codec");
        }

        // If extra data present, parse the audio specific config
        let asc = if let Some(extra_data_buf) = &params.extra_data {
            validate!(extra_data_buf.len() >= 2);
            AudioSpecificConfig::read(extra_data_buf)?
        }
        else {
            // Otherwise, assume there is no ASC and use the codec parameters for ADTS.
            let mut asc = AudioSpecificConfig::default();

            asc.object_type = AudioObjectType::Lc;
            asc.samples = 1024;

            asc.sample_rate = match params.sample_rate {
                Some(rate) => rate,
                None => return unsupported_error("aac: sample rate is required"),
            };

            asc.channels = params.channels.clone();

            asc
        };

        // The channel configuration must be known.
        //
        // TODO: Support getting this from program configuration element (PCE). However, this would
        // require deferring the rest of the initialization until the PCE has been read.
        let channels = match &asc.channels {
            Some(channels) => channels.clone(),
            _ => return unsupported_error("aac: channels or channel layout is required"),
        };

        // Check complexity.
        if asc.object_type != AudioObjectType::Lc || asc.sbr_present || asc.samples != 1024 {
            return unsupported_error("aac: aac too complex");
        }

        let sbinfo = GASubbandInfo::find(asc.sample_rate);
        let num_channels = channels.count();

        // Mono and stereo may be given as a bare channel count rather than a positioned layout.
        let (layout, elements) = match num_channels {
            1 => (ElementLayout::Fixed, vec![cpe::ChannelPair::new(false, 0, sbinfo)]),
            2 => (ElementLayout::Learned, Vec::new()),
            _ => match predefined_elements(&channels) {
                Some(elements) => (
                    ElementLayout::Fixed,
                    elements.iter().map(|elem| elem.new_decoder(&channels, sbinfo)).collect(),
                ),
                None => return unsupported_error("aac: unsupported channel layout"),
            },
        };

        // Clone and amend the codec parameters with information from the extra data.
        let mut params = params.clone();

        params.with_channels(channels.clone()).with_sample_rate(asc.sample_rate);

        let buf = AudioBuffer::new(AudioSpec::new(asc.sample_rate, channels), asc.samples);

        Ok(AacDecoder {
            asc,
            num_channels,
            layout,
            elements,
            lcg: Lcg::new(0x1f2e3d4c), // Use the same seed as ffmpeg for symphonia-check.
            dsp: dsp::Dsp::new(),
            sbinfo,
            params,
            buf,
        })
    }

    /// Checks the `idx`-th element of the current frame, whose first channel is the `first_ch`-th
    /// channel in bitstream order. Unseen elements are appended to learned layouts.
    fn check_element(&mut self, idx: usize, first_ch: usize, width: ElementWidth) -> Result<()> {
        let (is_pair, last_ch) = match width {
            ElementWidth::Single => (false, first_ch),
            ElementWidth::Pair => (true, first_ch + 1),
        };
        validate!(last_ch < self.num_channels);

        if let Some(elem) = self.elements.get(idx) {
            validate!(elem.is_pair == is_pair);
        }
        else {
            validate!(self.layout == ElementLayout::Learned);
            // Learned layouts only have two channels, so bitstream order is output order.
            self.elements.push(cpe::ChannelPair::new(is_pair, first_ch, self.sbinfo));
        }

        Ok(())
    }

    fn decode_ga<B: ReadBitsLtr + FiniteBitStream>(&mut self, bs: &mut B) -> Result<()> {
        let mut cur_elem = 0;
        let mut cur_ch = 0;
        while bs.bits_left() > 3 {
            let id = bs.read_bits_leq32(3)?;

            match id {
                0 => {
                    // ID_SCE
                    let _tag = bs.read_bits_leq32(4)?;
                    self.check_element(cur_elem, cur_ch, ElementWidth::Single)?;
                    self.elements[cur_elem].decode_ga_sce(bs, &mut self.lcg, self.asc.object_type)?;
                    cur_elem += 1;
                    cur_ch += 1;
                }
                1 => {
                    // ID_CPE
                    let _tag = bs.read_bits_leq32(4)?;
                    self.check_element(cur_elem, cur_ch, ElementWidth::Pair)?;
                    self.elements[cur_elem].decode_ga_cpe(bs, &mut self.lcg, self.asc.object_type)?;
                    cur_elem += 1;
                    cur_ch += 2;
                }
                2 => {
                    // ID_CCE
                    return unsupported_error("aac: coupling channel element");
                }
                3 => {
                    // ID_LFE
                    let _tag = bs.read_bits_leq32(4)?;
                    self.check_element(cur_elem, cur_ch, ElementWidth::Single)?;
                    self.elements[cur_elem].decode_ga_sce(bs, &mut self.lcg, self.asc.object_type)?;
                    cur_elem += 1;
                    cur_ch += 1;
                }
                4 => {
                    // ID_DSE
                    let _id = bs.read_bits_leq32(4)?;
                    let align = bs.read_bool()?;
                    let mut count = bs.read_bits_leq32(8)?;
                    if count == 255 {
                        count += bs.read_bits_leq32(8)?;
                    }
                    if align {
                        bs.realign(); // ????
                    }
                    bs.ignore_bits(count * 8)?; // no SBR payload or such
                }
                5 => {
                    // ID_PCE
                    return unsupported_error("aac: program config");
                }
                6 => {
                    // ID_FIL
                    let mut count = bs.read_bits_leq32(4)? as usize;
                    if count == 15 {
                        count += bs.read_bits_leq32(8)? as usize;
                        count -= 1;
                    }

                    // Check if the ID_FIL element contains SBR data. Note that ID_FIL elements with
                    // SBR data may not contain other extension payloads.
                    if count > 0 {
                        let ext_type = bs.read_bits_leq32(4)?;

                        match ext_type {
                            // EXT_SBR_DATA (0xd)
                            // EXT_SBR_DATA_CRC (0xe)
                            0xd | 0xe => self.asc.sbr_present = true,
                            // EXT_FILL (0x0)
                            // EXT_FILL_DATA (0x1)
                            // EXT_DATA_ELEMENT (0x2)
                            // EXT_DYNAMIC_RANGE (0xb)
                            // EXT_SAC_DATA (0xc)
                            _ => (),
                        }

                        // Ignore extension payload(s).
                        bs.ignore_bits(4)?;
                        for _ in 0..count - 1 {
                            bs.ignore_bits(8)?;
                        }
                    }
                }
                7 => {
                    // ID_TERM
                    break;
                }
                _ => unreachable!(),
            };
        }

        // Ensure every configured output channel was decoded before synthesizing into the
        // uninitialized audio buffer.
        validate!(cur_ch == self.num_channels);

        let rate_idx = GASubbandInfo::find_idx(self.asc.sample_rate);
        for elem in &mut self.elements[..cur_elem] {
            elem.synth_audio(&mut self.dsp, &mut self.buf, rate_idx);
        }
        Ok(())
    }

    // fn flush(&mut self) {
    //     for pair in self.pairs.iter_mut() {
    //         pair.ics[0].delay = [0.0; 1024];
    //         pair.ics[1].delay = [0.0; 1024];
    //     }
    // }

    fn decode_inner(&mut self, packet: &PacketRef<'_>) -> Result<()> {
        // Clear the audio output buffer.
        self.buf.clear();
        self.buf.render_uninit(None);

        let mut bs = BitReaderLtr::new(packet.data);

        let was_learning = self.elements.is_empty();

        // Choose decode step based on the object type.
        let res = match self.asc.object_type {
            AudioObjectType::Lc => self.decode_ga(&mut bs),
            _ => unsupported_error("aac: object type"),
        };

        // Do not learn a layout from a frame that failed to decode.
        if res.is_err() && was_learning {
            self.elements.clear();
        }

        res
    }
}

impl AudioDecoder for AacDecoder {
    fn reset(&mut self) {
        match self.layout {
            ElementLayout::Fixed => self.elements.iter_mut().for_each(|elem| elem.reset()),
            ElementLayout::Learned => self.elements.clear(),
        }
    }

    fn codec_info(&self) -> &CodecInfo {
        // Only one codec is supported.
        &Self::supported_codecs().first().expect("at least one codec registered").info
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

impl RegisterableAudioDecoder for AacDecoder {
    fn try_registry_new(
        params: &AudioCodecParameters,
        opts: &AudioDecoderOptions,
    ) -> Result<Box<dyn AudioDecoder>>
    where
        Self: Sized,
    {
        Ok(Box::new(AacDecoder::try_new(params, opts)?))
    }

    fn supported_codecs() -> &'static [SupportedAudioCodec] {
        use symphonia_core::codecs::audio::well_known::profiles::CODEC_PROFILE_AAC_LC;

        &[support_audio_codec!(
            CODEC_ID_AAC,
            "aac",
            "Advanced Audio Coding",
            &[codec_profile!(CODEC_PROFILE_AAC_LC, "aac-lc", "Low Complexity"),]
        )]
    }
}

#[cfg(test)]
mod tests;
