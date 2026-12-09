// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bitstream_io::BitWriter;

use symphonia_core::audio::{Audio, Position};
use symphonia_core::errors::Error;

use super::{ElementSpec, ID_SCE, decode, finish, lc_asc, new_decoder_asc, put_element};

#[test]
fn verify_incomplete_frames_rejected() {
    let mut dec = new_decoder_asc(lc_asc(2)).unwrap();

    // Prime both output planes with a valid dual-mono frame before decoding only one SCE.
    let left = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_LEFT] };
    let right = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_RIGHT] };
    let mut full = BitWriter::new(Vec::new());
    for (tag, elem) in [&left, &right].into_iter().enumerate() {
        put_element(&mut full, elem, tag as u32);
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
    put_element(&mut partial, &left, 0);
    let partial_packet = finish(partial);
    assert!(matches!(decode(&mut dec, &partial_packet), Err(Error::DecodeError(_))));
    assert_eq!(dec.buf.frames(), 0);

    // Subsequent valid stereo frames still decode cleanly.
    decode(&mut dec, &full_packet).unwrap();
    assert_eq!(dec.buf.frames(), 1024);
}
