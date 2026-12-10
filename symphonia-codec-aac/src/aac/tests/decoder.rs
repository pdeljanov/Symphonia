// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bitstream_io::BitWriter;

use symphonia_core::audio::{Audio, Position};
use symphonia_core::codecs::audio::AudioDecoder;
use symphonia_core::errors::Error;

use crate::aac::ElementWidth;

use super::{
    ElementSpec, ID_CPE, ID_SCE, Window, decode, finish, lc_asc, new_decoder_asc, put_element,
};

#[test]
fn verify_incomplete_frames_rejected() {
    let mut dec = new_decoder_asc(lc_asc(2)).unwrap();

    // Prime both output planes with a valid dual-mono frame before decoding only one SCE.
    let left = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_LEFT] };
    let right = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_RIGHT] };
    let mut full = BitWriter::new(Vec::new());
    for (tag, elem) in [&left, &right].into_iter().enumerate() {
        put_element(&mut full, elem, tag as u32, Position::FRONT_RIGHT, Window::Separate);
    }
    let full_packet = finish(full);
    decode(&mut dec, &full_packet).unwrap();

    // Empty packet.
    assert!(matches!(decode(&mut dec, &[]), Err(Error::DecodeError(_))));
    assert_eq!(dec.buf.frames(), 0);

    // ID_END-only packet.
    let term_only = finish(BitWriter::new(Vec::new()));
    assert!(matches!(decode(&mut dec, &term_only), Err(Error::DecodeError(_))));
    assert_eq!(dec.buf.frames(), 0);

    // Partial packet containing only the first SCE element (1 of 2 channels).
    let mut partial = BitWriter::new(Vec::new());
    put_element(&mut partial, &left, 0, Position::FRONT_LEFT, Window::Separate);
    let partial_packet = finish(partial);
    assert!(matches!(decode(&mut dec, &partial_packet), Err(Error::DecodeError(_))));
    assert_eq!(dec.buf.frames(), 0);

    // Subsequent valid stereo frames still decode cleanly.
    decode(&mut dec, &full_packet).unwrap();
    assert_eq!(dec.buf.frames(), 1024);
}

#[test]
fn verify_element_channel_bounds() {
    let mut stereo = new_decoder_asc(lc_asc(2)).unwrap();
    assert!(
        matches!(stereo.check_element(0, 1, ElementWidth::Pair), Err(Error::DecodeError(_))),
        "a pair cannot start at the final channel"
    );
    assert!(
        matches!(stereo.check_element(0, 2, ElementWidth::Single), Err(Error::DecodeError(_))),
        "an element cannot start past the final channel"
    );
    assert!(stereo.elements.is_empty(), "rejected elements must not be learned");
}

#[test]
fn verify_corrupt_initial_packet_does_not_poison_decoder() {
    // 2-channel: an all-zero packet starts pushing an SCE before hitting EOF; pairs must roll
    // back so a subsequent stereo CPE packet succeeds, and reset() allows switching between
    // stereo (1x CPE) and dual-mono (2x SCE).
    let mut dec2 = new_decoder_asc(lc_asc(2)).unwrap();
    assert!(decode(&mut dec2, &[0u8; 5]).is_err());
    assert!(dec2.elements.is_empty());

    let mut stereo = BitWriter::new(Vec::new());
    let stereo_cpe =
        ElementSpec { id: ID_CPE, speakers: &[Position::FRONT_LEFT, Position::FRONT_RIGHT] };
    put_element(&mut stereo, &stereo_cpe, 0, Position::FRONT_LEFT, Window::Separate);
    decode(&mut dec2, &finish(stereo)).unwrap();

    dec2.reset();
    let mut dual_mono = BitWriter::new(Vec::new());
    let left_sce = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_LEFT] };
    let right_sce = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_RIGHT] };
    put_element(&mut dual_mono, &left_sce, 0, Position::FRONT_LEFT, Window::Separate);
    put_element(&mut dual_mono, &right_sce, 1, Position::FRONT_RIGHT, Window::Separate);
    decode(&mut dec2, &finish(dual_mono)).unwrap();
}
