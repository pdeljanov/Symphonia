// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use bitstream_io::BitWriter;

use symphonia_core::audio::{Audio, Channels, Position, layouts};
use symphonia_core::codecs::audio::AudioDecoder;
use symphonia_core::errors::Error;

use crate::aac::ElementWidth;

use super::{
    ElementSpec, ID_SCE, Window, decode, elements, energy, finish, lc_asc, new_decoder,
    new_decoder_asc, put_element,
};

#[test]
fn verify_lc_speaker_mapping() {
    for config in 1..=7 {
        for &active in elements(config).iter().flat_map(|elem| elem.speakers) {
            let asc_decoder = new_decoder_asc(lc_asc(config)).unwrap();
            let channels = asc_decoder.codec_params().channels.clone().unwrap();
            for mut dec in [asc_decoder, new_decoder(channels).unwrap()] {
                let mut w = BitWriter::new(Vec::new());
                for (tag, elem) in elements(config).iter().enumerate() {
                    put_element(&mut w, elem, tag as u32, active, Window::Separate);
                }
                decode(&mut dec, &finish(w)).unwrap();

                for &speaker in elements(config).iter().flat_map(|elem| elem.speakers) {
                    let samples = dec.buf.plane_by_position(speaker).unwrap();
                    assert_eq!(
                        samples.len(),
                        1024,
                        "config={config}, active={active:?}, speaker={speaker:?}"
                    );
                    assert!(
                        samples.iter().all(|sample| sample.is_finite()),
                        "config={config}, active={active:?}, speaker={speaker:?}: not finite"
                    );
                    assert_eq!(
                        energy(samples) > 0.0,
                        speaker == active,
                        "config={config}, active={active:?}, speaker={speaker:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn verify_multichannel_common_window_cpe() {
    for config in 2..=7 {
        let all_speakers: Vec<Position> =
            elements(config).iter().flat_map(|elem| elem.speakers).copied().collect();

        // Single active speaker per frame: verifies common_window CPE decoding routes each
        // channel cleanly without M/S leaking PNS noise into the silent sibling channel.
        for &active in &all_speakers {
            let mut dec = new_decoder_asc(lc_asc(config)).unwrap();
            let mut w = BitWriter::new(Vec::new());
            for (tag, elem) in elements(config).iter().enumerate() {
                put_element(&mut w, elem, tag as u32, active, Window::Common);
            }
            decode(&mut dec, &finish(w)).unwrap();

            for &speaker in &all_speakers {
                let samples = dec.buf.plane_by_position(speaker).unwrap();
                assert!(
                    samples.iter().all(|sample| sample.is_finite()),
                    "config={config}, active={active:?}, speaker={speaker:?} had non-finite samples"
                );
                assert_eq!(
                    energy(samples) > 0.0,
                    speaker == active,
                    "common_window config={config}, active={active:?}, speaker={speaker:?}"
                );
            }
        }

        // All speakers active simultaneously with common_window = true.
        let mut dec = new_decoder_asc(lc_asc(config)).unwrap();
        let all_active = all_speakers.iter().copied().fold(Position::empty(), |acc, p| acc | p);
        let mut w = BitWriter::new(Vec::new());
        for (tag, elem) in elements(config).iter().enumerate() {
            put_element(&mut w, elem, tag as u32, all_active, Window::Common);
        }
        decode(&mut dec, &finish(w)).unwrap();

        for (i, &speaker_a) in all_speakers.iter().enumerate() {
            let samples_a = dec.buf.plane_by_position(speaker_a).unwrap();
            assert!(
                energy(samples_a) > 0.0,
                "common_window config={config}, speaker={speaker_a:?} should be non-silent"
            );
            for &speaker_b in &all_speakers[i + 1..] {
                let samples_b = dec.buf.plane_by_position(speaker_b).unwrap();
                assert_ne!(
                    samples_a, samples_b,
                    "common_window config={config}, speakers {speaker_a:?} and {speaker_b:?} produced identical waveforms"
                );
            }
        }
    }
}

#[test]
fn verify_multichannel_pns_uncorrelated() {
    for config in 3..=7 {
        let mut dec = new_decoder_asc(lc_asc(config)).unwrap();
        let all_speakers: Vec<Position> =
            elements(config).iter().flat_map(|elem| elem.speakers).copied().collect();
        let active = all_speakers.iter().copied().fold(Position::empty(), |acc, p| acc | p);

        let mut w = BitWriter::new(Vec::new());
        for (tag, elem) in elements(config).iter().enumerate() {
            put_element(&mut w, elem, tag as u32, active, Window::Separate);
        }
        decode(&mut dec, &finish(w)).unwrap();

        for (i, &speaker_a) in all_speakers.iter().enumerate() {
            let samples_a = dec.buf.plane_by_position(speaker_a).unwrap();
            assert!(
                energy(samples_a) > 0.0,
                "config={config}, speaker={speaker_a:?} should be non-silent"
            );
            for &speaker_b in &all_speakers[i + 1..] {
                let samples_b = dec.buf.plane_by_position(speaker_b).unwrap();
                assert_ne!(
                    samples_a, samples_b,
                    "config={config}, speakers {speaker_a:?} and {speaker_b:?} produced identical PNS noise"
                );
            }
        }
    }
}

#[test]
fn verify_invalid_predefined_elements() {
    let mut dec = new_decoder_asc(lc_asc(6)).unwrap();
    assert_eq!(dec.elements.len(), 4);
    assert!(
        matches!(dec.check_element(0, 0, ElementWidth::Pair), Err(Error::DecodeError(_))),
        "a pair cannot take the place of the center SCE"
    );
    assert!(
        matches!(dec.check_element(1, 1, ElementWidth::Single), Err(Error::DecodeError(_))),
        "an SCE cannot take the place of a CPE"
    );
    assert!(
        matches!(dec.check_element(0, 5, ElementWidth::Pair), Err(Error::DecodeError(_))),
        "a pair cannot start at the final channel"
    );
    assert!(
        matches!(dec.check_element(0, 6, ElementWidth::Single), Err(Error::DecodeError(_))),
        "an element cannot start past the final channel"
    );
    assert_eq!(dec.elements.len(), 4, "rejected elements must not be added");

    assert!(
        matches!(dec.check_element(4, 0, ElementWidth::Single), Err(Error::DecodeError(_))),
        "a fixed layout cannot gain an element"
    );
    assert_eq!(dec.elements.len(), 4, "rejected elements must not be added");
}

#[test]
fn verify_wrong_element_types_rejected() {
    let mut dec = new_decoder_asc(lc_asc(6)).unwrap();
    // 6x ID_SCE is invalid for the predefined 5.1 layout (SCE, CPE, CPE, LFE).
    let mut w = BitWriter::new(Vec::new());
    let sce = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] };
    for tag in 0..6 {
        put_element(&mut w, &sce, tag, Position::empty(), Window::Separate);
    }
    assert!(matches!(decode(&mut dec, &finish(w)), Err(Error::DecodeError(_))));
}

#[test]
fn verify_unsupported_layouts() {
    for channels in [
        Channels::None,
        Channels::Discrete(0),
        Channels::Discrete(6),
        Channels::Ambisonic(1),
        layouts::CHANNEL_LAYOUT_AAC_QUADRAPHONIC,
        layouts::CHANNEL_LAYOUT_AAC_6P1,
        layouts::CHANNEL_LAYOUT_7P1,
    ] {
        let res = new_decoder(channels.clone());
        assert!(
            matches!(res, Err(Error::Unsupported(_))),
            "expected Unsupported for layout {channels:?}, got {:?}",
            res.err()
        );
    }
    // Preserve support for callers providing only a mono or stereo channel count.
    for count in [1, 2] {
        let res = new_decoder(Channels::Discrete(count));
        assert!(res.is_ok(), "expected Discrete({count}) to be supported, got {:?}", res.err());
    }
}

#[test]
fn verify_incomplete_multichannel_frames_rejected() {
    let mut dec = new_decoder_asc(lc_asc(6)).unwrap();

    // Prime the output buffer with a valid 5.1 frame so unwritten planes would hold stale audio.
    let mut full = BitWriter::new(Vec::new());
    for (tag, elem) in elements(6).iter().enumerate() {
        put_element(&mut full, elem, tag as u32, Position::LFE1, Window::Separate);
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

    // Partial packet containing only the first SCE element (1 of 6 channels).
    let mut partial = BitWriter::new(Vec::new());
    let fc = ElementSpec { id: ID_SCE, speakers: &[Position::FRONT_CENTER] };
    put_element(&mut partial, &fc, 0, Position::FRONT_CENTER, Window::Separate);
    let partial_packet = finish(partial);
    assert!(matches!(decode(&mut dec, &partial_packet), Err(Error::DecodeError(_))));
    assert_eq!(dec.buf.frames(), 0);

    // Subsequent valid 5.1 frames still decode cleanly.
    decode(&mut dec, &full_packet).unwrap();
    assert_eq!(dec.buf.frames(), 1024);
}

#[test]
fn verify_corrupt_initial_multichannel_packet_does_not_poison_decoder() {
    // 5.1: an all-zero packet parses an SCE then fails at the CPE slot; valid packets must
    // still decode both before and after reset().
    let mut dec51 = new_decoder_asc(lc_asc(6)).unwrap();
    assert!(decode(&mut dec51, &[0u8; 8]).is_err());

    let mut valid51 = BitWriter::new(Vec::new());
    for (tag, elem) in elements(6).iter().enumerate() {
        put_element(&mut valid51, elem, tag as u32, Position::FRONT_LEFT, Window::Separate);
    }
    let valid51_packet = finish(valid51);
    decode(&mut dec51, &valid51_packet).unwrap();
    dec51.reset();
    decode(&mut dec51, &valid51_packet).unwrap();
}
