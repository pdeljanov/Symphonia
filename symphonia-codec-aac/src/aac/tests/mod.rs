// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bitstream_io::{BigEndian, BitWrite, BitWriter};

use symphonia_core::audio::{Channels, Position};
use symphonia_core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::errors::Result;
use symphonia_core::packet::PacketRef;
use symphonia_core::units::{Duration, Timestamp};

use crate::aac::AacDecoder;
use crate::aac::common::ONLY_LONG_SEQUENCE;

mod decoder;
mod multichannel;

const ID_SCE: u32 = 0;
const ID_CPE: u32 = 1;
const ID_LFE: u32 = 3;
const ID_END: u32 = 7;

/// Whether the two channels of a channel_pair_element() share one ics_info() (`common_window`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Window {
    Separate,
    Common,
}

struct ElementSpec {
    id: u32,
    speakers: &'static [Position],
}

/// Syntactic elements and their speakers, in bitstream order (ISO/IEC 14496-3:2001, Table 1.11).
fn elements(config: u32) -> &'static [ElementSpec] {
    match config {
        1 => &[ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] }],
        2 => {
            &[ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] }]
        }
        3 => &[
            ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] },
            ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] },
        ],
        4 => &[
            ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] },
            ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] },
            ElementSpec { id: ID_SCE, speakers: &[Position::REAR_CENTER] },
        ],
        5 => &[
            ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] },
            ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] },
            ElementSpec { id: ID_CPE, speakers: &[Position::REAR_LEFT, Position::REAR_RIGHT] },
        ],
        6 => &[
            ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] },
            ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] },
            ElementSpec { id: ID_CPE, speakers: &[Position::REAR_LEFT, Position::REAR_RIGHT] },
            ElementSpec { id: ID_LFE, speakers: &[Position::LFE1] },
        ],
        7 => &[
            ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] },
            ElementSpec {
                id: ID_CPE,
                speakers: &[Position::FRONT_LEFT_CENTER, Position::FRONT_RIGHT_CENTER],
            },
            ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] },
            ElementSpec { id: ID_CPE, speakers: &[Position::REAR_LEFT, Position::REAR_RIGHT] },
            ElementSpec { id: ID_LFE, speakers: &[Position::LFE1] },
        ],
        _ => unreachable!(),
    }
}

fn lc_asc(config: u32) -> BitWriter<Vec<u8>, BigEndian> {
    let mut asc = BitWriter::new(Vec::new());
    asc.write::<5, _>(2u32).unwrap(); // audioObjectType = AAC LC
    asc.write::<4, _>(7u32).unwrap(); // samplingFrequencyIndex = 22050 Hz
    asc.write::<4, _>(config).unwrap();
    asc.write::<3, _>(0u32).unwrap(); // GASpecificConfig()
    asc
}

fn put_element(
    w: &mut BitWriter<Vec<u8>, BigEndian>,
    elem: &ElementSpec,
    tag: u32,
    active: Position,
    window: Window,
) {
    w.write::<3, _>(elem.id).unwrap();
    w.write::<4, _>(tag).unwrap();
    // Only a channel_pair_element() can have a common window.
    let window = if elem.id == ID_CPE { window } else { Window::Separate };
    if elem.id == ID_CPE {
        w.write_bit(window == Window::Common).unwrap();
        if window == Window::Common {
            put_ics_info(w, 8);
            // ms_mask_present = none: keep noise independent for speaker mapping.
            w.write::<2, _>(0u32).unwrap();
        }
    }
    for &speaker in elem.speakers {
        put_ics(w, active.contains(speaker), window);
    }
}

fn put_ics_info(w: &mut BitWriter<Vec<u8>, BigEndian>, max_sfb: u32) {
    w.write_bit(false).unwrap(); // ics_reserved_bit
    w.write::<2, _>(u32::from(ONLY_LONG_SEQUENCE)).unwrap(); // window_sequence
    w.write_bit(false).unwrap(); // window_shape
    w.write::<6, _>(max_sfb).unwrap(); // max_sfb
    w.write_bit(false).unwrap(); // predictor_data_present
}

/// Write an individual_channel_stream() (Table 4.44) with a single long window.
///
/// If `noise` is false, the channel is silent (`max_sfb = 0`, or a `ZERO_HCB` section with a
/// common window). Otherwise, the first 8 scalefactor bands are coded by perceptual noise
/// substitution (4.6.13), such that the channel carries a low frequency noise signal.
fn put_ics(w: &mut BitWriter<Vec<u8>, BigEndian>, noise: bool, window: Window) {
    w.write::<8, _>(100u32).unwrap(); // global_gain
    if window == Window::Separate {
        put_ics_info(w, if noise { 8 } else { 0 });
    }
    if noise {
        // section_data(): one section of 8 bands coded with NOISE_HCB.
        w.write::<4, _>(13u32).unwrap();
        w.write::<5, _>(8u32).unwrap();
        // scale_factor_data(): the first noise energy is coded with 9 bits (offset 256), the
        // others are Huffman coded differences of zero (codeword '0').
        w.write::<9, _>(256u32 + 100).unwrap();
        for _ in 1..8 {
            w.write::<1, _>(0u32).unwrap();
        }
    }
    else if window == Window::Common {
        // section_data(): one section of 8 bands coded with ZERO_HCB.
        w.write::<4, _>(0u32).unwrap();
        w.write::<5, _>(8u32).unwrap();
    }
    w.write_bit(false).unwrap(); // pulse_data_present
    w.write_bit(false).unwrap(); // tns_data_present
    w.write_bit(false).unwrap(); // gain_control_data_present
}

/// Write ID_END and return the raw_data_block().
fn finish(mut w: BitWriter<Vec<u8>, BigEndian>) -> Vec<u8> {
    w.write::<3, _>(ID_END).unwrap();
    w.byte_align().unwrap();
    w.into_writer()
}

fn new_decoder_asc(mut asc: BitWriter<Vec<u8>, BigEndian>) -> Result<AacDecoder> {
    asc.byte_align().unwrap();
    AacDecoder::try_new(
        AudioCodecParameters::new()
            .for_codec(CODEC_ID_AAC)
            .with_extra_data(asc.into_writer().into_boxed_slice()),
        &AudioDecoderOptions::default(),
    )
}

fn decode(dec: &mut AacDecoder, data: &[u8]) -> Result<()> {
    dec.decode_ref(&PacketRef::new(0, Timestamp::new(0), Duration::new(1024), data)).map(|_| ())
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum()
}

fn new_decoder(channels: Channels) -> Result<AacDecoder> {
    AacDecoder::try_new(
        AudioCodecParameters::new()
            .for_codec(CODEC_ID_AAC)
            .with_sample_rate(22050)
            .with_channels(channels),
        &AudioDecoderOptions::default(),
    )
}
