// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use symphonia_codec_vorbis::VorbisDecoder;
use symphonia_core::codecs::audio::well_known::CODEC_ID_VORBIS;
use symphonia_core::codecs::audio::{AudioCodecParameters, AudioDecoderOptions};

/// The Vorbis identification header for a mono 44.1 kHz stream.
const IDENT_HEADER: &[u8] = b"\x01vorbis\0\0\0\0\x01\x44\xac\0\0\0\0\0\0\0\0\0\0\0\0\0\0\xb8\x01";

/// An LSb-first bit writer used to craft the setup header.
struct Bits {
    buf: Vec<u8>,
    pos: usize,
}

impl Bits {
    fn new(buf: Vec<u8>) -> Self {
        let pos = buf.len() * 8;
        Self { buf, pos }
    }

    fn put(&mut self, value: u32, count: usize) {
        for i in 0..count {
            if self.pos % 8 == 0 {
                self.buf.push(0);
            }

            let bit = ((value >> i) & 1) as u8;

            *self.buf.last_mut().expect("bit buffer is non-empty") |= bit << (self.pos % 8);
            self.pos += 1;
        }
    }
}

/// Build an extra data buffer with `count` codebooks that each contain codewords of `code_len`
/// bits. Using codewords one bit longer than a multiple of the 8-bit block width makes the
/// builder allocate a full lookup block for every codeword's final partial prefix.
fn crafted_extradata(count: u8, entries: u32, code_len: u8) -> Vec<u8> {
    let mut extra = IDENT_HEADER.to_vec();

    // Setup header packet type and Vorbis signature.
    let mut bits = Bits::new(b"\x05vorbis".to_vec());

    // The number of codebooks is stored minus one.
    bits.put(u32::from(count) - 1, 8);

    for _ in 0..count {
        bits.put(0x56_43_42, 24); // Sync word.
        bits.put(31, 16); // Dimensions.
        bits.put(entries, 24); // Number of entries.
        bits.put(1, 1); // Length ordered.
        bits.put(u32::from(code_len) - 1, 5);
        // All entries have the same length.
        bits.put(entries, 32 - entries.leading_zeros() as usize);
        bits.put(1, 4); // Lookup type 1.
        bits.put(0, 32); // Minimum value.
        bits.put(0, 32); // Delta value.
        bits.put(0, 5); // Value bits minus one.
        bits.put(0, 1); // Sequence.
    }

    extra.extend_from_slice(&bits.buf);
    extra
}

fn make_decoder(extra: Vec<u8>) -> symphonia_core::errors::Result<VorbisDecoder> {
    let mut params = AudioCodecParameters::new();
    params.for_codec(CODEC_ID_VORBIS).with_extra_data(extra.into_boxed_slice());
    VorbisDecoder::try_new(&params, &AudioDecoderOptions::default())
}

#[test]
fn oversized_codebook_lookup_table_is_rejected() {
    // One 65,536-entry codebook with 17-bit codewords would need a lookup table of about 8.4
    // million entries (around 100 MB).
    assert!(make_decoder(crafted_extradata(1, 1 << 16, 17)).is_err());
}

#[test]
fn codebook_lookup_table_budget_is_enforced_across_codebooks() {
    // Each 16,384-entry codebook needs a table of about 2.1 million entries. Four of them exceed
    // the per-setup budget even though each one is individually acceptable.
    assert!(make_decoder(crafted_extradata(8, 1 << 14, 17)).is_err());
}
