// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bitstream_io::{BigEndian, BitWrite, BitWriter};

use symphonia_core::audio::Position;
use symphonia_core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia_core::errors::Result;
use symphonia_core::packet::PacketRef;
use symphonia_core::units::{Duration, Timestamp};

use crate::aac::AacDecoder;
use crate::aac::common::ONLY_LONG_SEQUENCE;

mod decoder;

const ID_SCE: u32 = 0;
const ID_CPE: u32 = 1;
const ID_END: u32 = 7;

struct ElementSpec {
    id: u32,
    speakers: &'static [Position],
}

fn lc_asc(config: u32) -> BitWriter<Vec<u8>, BigEndian> {
    let mut asc = BitWriter::new(Vec::new());
    asc.write::<5, _>(2u32).unwrap(); // audioObjectType = AAC LC
    asc.write::<4, _>(7u32).unwrap(); // samplingFrequencyIndex = 22050 Hz
    asc.write::<4, _>(config).unwrap();
    asc.write::<3, _>(0u32).unwrap(); // GASpecificConfig()
    asc
}

/// Write a silent element with separate windows for channel pairs.
fn put_element(w: &mut BitWriter<Vec<u8>, BigEndian>, elem: &ElementSpec, tag: u32) {
    w.write::<3, _>(elem.id).unwrap();
    w.write::<4, _>(tag).unwrap();
    if elem.id == ID_CPE {
        w.write_bit(false).unwrap(); // common_window
    }
    for _ in elem.speakers {
        w.write::<8, _>(100u32).unwrap(); // global_gain
        w.write_bit(false).unwrap(); // ics_reserved_bit
        w.write::<2, _>(u32::from(ONLY_LONG_SEQUENCE)).unwrap(); // window_sequence
        w.write_bit(false).unwrap(); // window_shape
        w.write::<6, _>(0u32).unwrap(); // max_sfb: no spectral data
        w.write_bit(false).unwrap(); // predictor_data_present
        w.write_bit(false).unwrap(); // pulse_data_present
        w.write_bit(false).unwrap(); // tns_data_present
        w.write_bit(false).unwrap(); // gain_control_data_present
    }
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
