// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Integration tests for the standalone `ilst` atom parser.

use std::error::Error;
use std::io::Cursor;
use std::num::NonZeroU8;

use symphonia_core::errors::Error as SymphoniaError;
use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::meta::well_known::METADATA_ID_ISOMP4;
use symphonia_core::meta::{
    ColorMode, ColorModel, MetadataRevision, RawValue, StandardTag, StandardVisualKey, Tag,
};
use symphonia_format_isomp4::{IsoMp4Reader, read_ilst};

fn push_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_be_bytes());
}

fn push_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_be_bytes());
}

fn push_u64(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_be_bytes());
}

/// Build an atom with a 32-bit size field.
fn atom(atom_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    push_u32(&mut out, (8 + payload.len()) as u32);
    out.extend_from_slice(atom_type);
    out.extend_from_slice(payload);
    out
}

/// Build an atom with a 64-bit size field.
fn atom64(atom_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + payload.len());
    push_u32(&mut out, 1);
    out.extend_from_slice(atom_type);
    push_u64(&mut out, (16 + payload.len()) as u64);
    out.extend_from_slice(payload);
    out
}

/// Build an atom with a size field of 0, indicating the atom extends to the end of the stream.
fn atom_to_end(atom_type: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    push_u32(&mut out, 0);
    out.extend_from_slice(atom_type);
    out.extend_from_slice(payload);
    out
}

/// Build an ilst `data` atom.
fn data_atom(data_type: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + 4 + 4 + payload.len());
    out.push(0); // version
    out.extend_from_slice(&data_type.to_be_bytes()[1..]); // flags: well-known data type
    push_u16(&mut out, 0); // country
    push_u16(&mut out, 0); // language
    out.extend_from_slice(payload);
    atom(b"data", &out)
}

/// Build an ilst metadata tag atom containing a single `data` atom.
fn tag_atom(atom_type: &[u8; 4], data_type: u32, payload: &[u8]) -> Vec<u8> {
    atom(atom_type, &data_atom(data_type, payload))
}

/// Minimal PNG: signature, IHDR chunk (16x16, 8-bit truecolor), and CRC.
fn minimal_png() -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    push_u32(&mut png, 13); // IHDR chunk length
    png.extend_from_slice(b"IHDR");
    push_u32(&mut png, 16); // width
    push_u32(&mut png, 16); // height
    png.push(8); // bit depth
    png.push(2); // color type: truecolor
    png.extend_from_slice(&[0, 0, 0]); // compression, filter, interlace
    push_u32(&mut png, 0x0000_0000); // CRC (not validated)
    png
}

/// Build the children of an ilst atom:
/// - `\xa9nam`: "Test Title"
/// - `\xa9ART`: "Test Artist"
/// - `trkn`: track 1 of 10
/// - `----`: com.apple.iTunes:ISRC = "USABC1234567"
fn ilst_children() -> Vec<u8> {
    let mut children = Vec::new();
    children.extend_from_slice(&tag_atom(b"\xa9nam", 1, b"Test Title"));
    children.extend_from_slice(&tag_atom(b"\xa9ART", 1, b"Test Artist"));
    children.extend_from_slice(&tag_atom(b"trkn", 0, &[0, 0, 0, 1, 0, 10, 0, 0]));

    let mut freeform = Vec::new();
    freeform.extend_from_slice(&atom(
        b"mean",
        &[
            0, 0, 0, 0, b'c', b'o', b'm', b'.', b'a', b'p', b'p', b'l', b'e', b'.', b'i', b'T',
            b'u', b'n', b'e', b's',
        ],
    ));
    freeform.extend_from_slice(&atom(b"name", &[0, 0, 0, 0, b'I', b'S', b'R', b'C']));
    freeform.extend_from_slice(&data_atom(1, b"USABC1234567"));
    children.extend_from_slice(&atom(b"----", &freeform));

    children
}

/// Build a minimal standalone ilst box containing the standard test tags.
fn ilst_box() -> Vec<u8> {
    atom(b"ilst", &ilst_children())
}

fn media_tags(rev: &MetadataRevision) -> Vec<(String, RawValue, Option<StandardTag>)> {
    rev.media
        .tags
        .iter()
        .map(|tag: &Tag| (tag.raw.key.clone(), tag.raw.value.clone(), tag.std.clone()))
        .collect()
}

#[test]
fn read_ilst_parses_standard_tags() -> Result<(), Box<dyn Error>> {
    let rev = read_ilst(&ilst_box())?;

    assert_eq!(rev.info.metadata, METADATA_ID_ISOMP4);

    let title = "Test Title".to_string();
    let artist = "Test Artist".to_string();
    let isrc = "USABC1234567".to_string();

    assert_eq!(
        media_tags(&rev),
        vec![
            (
                "\u{a9}nam".to_string(),
                RawValue::from(title.as_str()),
                Some(StandardTag::TrackTitle(title.into())),
            ),
            (
                "\u{a9}ART".to_string(),
                RawValue::from(artist.as_str()),
                Some(StandardTag::Artist(artist.into())),
            ),
            ("trkn".to_string(), RawValue::from(1u16), Some(StandardTag::TrackNumber(1)),),
            ("trkn".to_string(), RawValue::from(10u16), Some(StandardTag::TrackTotal(10)),),
            (
                "com.apple.iTunes:ISRC".to_string(),
                RawValue::from(isrc.as_str()),
                Some(StandardTag::IdentIsrc(isrc.into())),
            ),
        ]
    );

    Ok(())
}

#[test]
fn read_ilst_parses_cover_visual() -> Result<(), Box<dyn Error>> {
    let png = minimal_png();
    let ilst = atom(b"ilst", &tag_atom(b"covr", 14, &png));

    let rev = read_ilst(&ilst)?;

    assert!(rev.media.tags.is_empty());
    assert_eq!(rev.media.visuals.len(), 1);

    let visual = &rev.media.visuals[0];
    assert_eq!(visual.media_type.as_deref(), Some("image/png"));
    assert_eq!(visual.dimensions.map(|size| (size.width, size.height)), Some((16, 16)));
    assert_eq!(
        visual.color_mode,
        Some(ColorMode::Direct(ColorModel::RGB(NonZeroU8::new(8).unwrap())))
    );
    assert_eq!(visual.usage, Some(StandardVisualKey::FrontCover));
    assert_eq!(&*visual.data, png.as_slice());

    Ok(())
}

#[test]
fn read_ilst_accepts_64bit_atom_header() -> Result<(), Box<dyn Error>> {
    let ilst = atom64(b"ilst", &ilst_children());

    let rev = read_ilst(&ilst)?;
    let expected = read_ilst(&ilst_box())?;

    assert_eq!(media_tags(&rev), media_tags(&expected));

    Ok(())
}

#[test]
fn read_ilst_accepts_open_ended_atom() -> Result<(), Box<dyn Error>> {
    let ilst = atom_to_end(b"ilst", &ilst_children());

    let rev = read_ilst(&ilst)?;
    let expected = read_ilst(&ilst_box())?;

    assert_eq!(media_tags(&rev), media_tags(&expected));

    Ok(())
}

#[test]
fn read_ilst_rejects_non_ilst_atom() {
    let err = read_ilst(&atom(b"free", &[])).unwrap_err();

    match err {
        SymphoniaError::DecodeError(msg) => {
            assert!(msg.contains("ilst"), "unexpected message: {msg}")
        }
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[test]
fn read_ilst_rejects_truncated_input() {
    let ilst = ilst_box();

    for len in 0..ilst.len() {
        assert!(read_ilst(&ilst[..len]).is_err(), "truncated ilst of {len} bytes was accepted");
    }

    // Trailing garbage that is too short to form an atom is ignored.
    let mut padded = ilst.clone();
    padded.extend_from_slice(&[0; 4]);
    assert!(read_ilst(&padded).is_ok());
}

// Minimal complete MP4 builder used to verify that the standalone parser yields the same metadata
// as `IsoMp4Reader` for the same ilst bytes.

fn mvhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut payload = vec![0u8; 4];
    push_u32(&mut payload, 0); // creation time
    push_u32(&mut payload, 0); // modification time
    push_u32(&mut payload, timescale);
    push_u32(&mut payload, duration);
    push_u32(&mut payload, 0x0001_0000); // rate
    push_u16(&mut payload, 0x0100); // volume
    atom(b"mvhd", &payload)
}

fn audio_sample_entry_sowt() -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&[0; 6]); // reserved
    push_u16(&mut payload, 1); // data reference index
    push_u16(&mut payload, 0); // version
    payload.extend_from_slice(&[0; 6]); // revision, vendor
    push_u16(&mut payload, 2); // channel count
    push_u16(&mut payload, 16); // sample size
    payload.extend_from_slice(&[0; 4]); // compression id, packet size
    push_u32(&mut payload, 44100 << 16); // sample rate (16.16 fixed point)
    atom(b"sowt", &payload)
}

fn stbl(sample_size: u32, chunk_offset: u32) -> Vec<u8> {
    let mut stsd_payload = vec![0u8; 4];
    push_u32(&mut stsd_payload, 1); // entry count
    stsd_payload.extend_from_slice(&audio_sample_entry_sowt());

    let mut stts_payload = vec![0u8; 4];
    push_u32(&mut stts_payload, 1); // entry count
    push_u32(&mut stts_payload, 1); // sample count
    push_u32(&mut stts_payload, 1000); // sample delta

    let mut stsc_payload = vec![0u8; 4];
    push_u32(&mut stsc_payload, 1); // entry count
    push_u32(&mut stsc_payload, 1); // first chunk
    push_u32(&mut stsc_payload, 1); // samples per chunk
    push_u32(&mut stsc_payload, 1); // sample description index

    let mut stsz_payload = vec![0u8; 4];
    push_u32(&mut stsz_payload, 0); // variable sample sizes
    push_u32(&mut stsz_payload, 1); // sample count
    push_u32(&mut stsz_payload, sample_size);

    let mut stco_payload = vec![0u8; 4];
    push_u32(&mut stco_payload, 1); // entry count
    push_u32(&mut stco_payload, chunk_offset);

    let mut children = Vec::new();
    children.extend_from_slice(&atom(b"stsd", &stsd_payload));
    children.extend_from_slice(&atom(b"stts", &stts_payload));
    children.extend_from_slice(&atom(b"stsc", &stsc_payload));
    children.extend_from_slice(&atom(b"stsz", &stsz_payload));
    children.extend_from_slice(&atom(b"stco", &stco_payload));
    atom(b"stbl", &children)
}

fn trak(chunk_offset: u32) -> Vec<u8> {
    let mut tkhd_payload = vec![0u8; 4];
    push_u32(&mut tkhd_payload, 0); // creation time
    push_u32(&mut tkhd_payload, 0); // modification time
    push_u32(&mut tkhd_payload, 1); // track id
    push_u32(&mut tkhd_payload, 0); // reserved
    push_u32(&mut tkhd_payload, 1000); // duration
    push_u64(&mut tkhd_payload, 0); // reserved
    push_u16(&mut tkhd_payload, 0); // layer
    push_u16(&mut tkhd_payload, 0); // alternate group
    push_u16(&mut tkhd_payload, 0x0100); // volume

    let mut mdhd_payload = vec![0u8; 4];
    push_u32(&mut mdhd_payload, 0); // creation time
    push_u32(&mut mdhd_payload, 0); // modification time
    push_u32(&mut mdhd_payload, 1000); // timescale
    push_u32(&mut mdhd_payload, 1000); // duration
    push_u16(&mut mdhd_payload, 0x55c4); // language: "und"
    push_u16(&mut mdhd_payload, 0); // quality

    let mut hdlr_payload = vec![0u8; 4];
    hdlr_payload.extend_from_slice(&[0; 4]); // pre-defined
    hdlr_payload.extend_from_slice(b"soun"); // handler
    hdlr_payload.extend_from_slice(&[0; 12]); // reserved

    let mut smhd_payload = vec![0u8; 4];
    push_u16(&mut smhd_payload, 0); // balance
    push_u16(&mut smhd_payload, 0); // reserved

    let mut minf_children = Vec::new();
    minf_children.extend_from_slice(&atom(b"smhd", &smhd_payload));
    minf_children.extend_from_slice(&stbl(4, chunk_offset));

    let mut mdia_children = Vec::new();
    mdia_children.extend_from_slice(&atom(b"mdhd", &mdhd_payload));
    mdia_children.extend_from_slice(&atom(b"hdlr", &hdlr_payload));
    mdia_children.extend_from_slice(&atom(b"minf", &minf_children));

    let mut trak_children = Vec::new();
    trak_children.extend_from_slice(&atom(b"tkhd", &tkhd_payload));
    trak_children.extend_from_slice(&atom(b"mdia", &mdia_children));
    atom(b"trak", &trak_children)
}

/// Build a minimal MP4 file with a single audio track and the provided ilst box under
/// `moov/udta/meta/ilst`.
fn mp4_with_ilst(ilst: &[u8]) -> Vec<u8> {
    let mut ftyp_payload = Vec::new();
    ftyp_payload.extend_from_slice(b"isom");
    ftyp_payload.extend_from_slice(&0u32.to_be_bytes());
    ftyp_payload.extend_from_slice(b"isom");
    ftyp_payload.extend_from_slice(b"mp41");
    let ftyp = atom(b"ftyp", &ftyp_payload);

    // The size of moov does not depend on the chunk offset value.
    let build_moov = |chunk_offset: u32| -> Vec<u8> {
        let mut meta_payload = vec![0u8; 4];
        meta_payload.extend_from_slice(ilst);

        let mut udta_payload = Vec::new();
        udta_payload.extend_from_slice(&atom(b"meta", &meta_payload));

        let mut moov_payload = mvhd(1000, 1000);
        moov_payload.extend_from_slice(&trak(chunk_offset));
        moov_payload.extend_from_slice(&atom(b"udta", &udta_payload));
        atom(b"moov", &moov_payload)
    };

    let placeholder = build_moov(0);
    let chunk_offset = (ftyp.len() + placeholder.len() + 8) as u32;
    let moov = build_moov(chunk_offset);

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&ftyp);
    bytes.extend_from_slice(&moov);
    bytes.extend_from_slice(&atom(b"mdat", b"a000"));
    bytes
}

#[test]
fn read_ilst_matches_full_mp4_reader() -> Result<(), Box<dyn Error>> {
    let ilst = ilst_box();

    let standalone = read_ilst(&ilst)?;

    let mss =
        MediaSourceStream::new(Box::new(Cursor::new(mp4_with_ilst(&ilst))), Default::default());
    let mut reader = IsoMp4Reader::try_new(mss, FormatOptions::default())?;

    let reader_rev = reader
        .metadata()
        .current()
        .expect("full MP4 reader did not produce a metadata revision")
        .clone();

    assert_eq!(media_tags(&reader_rev), media_tags(&standalone));

    Ok(())
}
