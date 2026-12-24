// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Integration tests for the standalone Matroska `Tags` element parser.

use std::error::Error;
use std::io::Cursor;

use symphonia_core::errors::Error as SymphoniaError;
use symphonia_core::formats::{FormatOptions, FormatReader};
use symphonia_core::io::MediaSourceStream;
use symphonia_core::meta::well_known::METADATA_ID_MATROSKA;
use symphonia_core::meta::{MetadataRevision, RawValue, StandardTag, Tag};
use symphonia_format_mkv::{MkvReader, read_tags};

// Minimal EBML/Matroska writer used to build synthetic test data.

fn vint_size(n: usize) -> Vec<u8> {
    if n < 0x7f {
        return vec![0x80 | n as u8];
    }
    if n < 0x3fff {
        return vec![0x40 | (n >> 8) as u8, n as u8];
    }
    if n < 0x1f_ffff {
        return vec![0x20 | (n >> 16) as u8, (n >> 8) as u8, n as u8];
    }
    vec![0x10 | (n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8]
}

fn elem(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut buf = id.to_vec();
    buf.extend(vint_size(payload.len()));
    buf.extend_from_slice(payload);
    buf
}

fn master(id: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    elem(id, &children.concat())
}

fn uint(id: &[u8], val: u64) -> Vec<u8> {
    let bytes = val.to_be_bytes();
    let start = bytes.iter().position(|&b| b != 0).unwrap_or(bytes.len() - 1);
    elem(id, &bytes[start..])
}

fn string(id: &[u8], s: &str) -> Vec<u8> {
    elem(id, s.as_bytes())
}

fn float(id: &[u8], val: f64) -> Vec<u8> {
    elem(id, &val.to_be_bytes())
}

// Matroska element IDs.
const SEGMENT: &[u8] = &[0x18, 0x53, 0x80, 0x67];
const TAGS: &[u8] = &[0x12, 0x54, 0xC3, 0x67];
const TAG: &[u8] = &[0x73, 0x73];
const TARGETS: &[u8] = &[0x63, 0xC0];
const TARGET_TYPE_VALUE: &[u8] = &[0x68, 0xCA];
const TARGET_TYPE: &[u8] = &[0x63, 0xCA];
const TAG_TRACK_UID: &[u8] = &[0x63, 0xC5];
const SIMPLE_TAG: &[u8] = &[0x67, 0xC8];
const TAG_NAME: &[u8] = &[0x45, 0xA3];
const TAG_STRING: &[u8] = &[0x44, 0x87];

const TRACK_UID: u64 = 1001;

fn simple_tag(name: &str, value: &str) -> Vec<u8> {
    master(SIMPLE_TAG, &[string(TAG_NAME, name), string(TAG_STRING, value)])
}

/// Build a `Tags` element exercising media-level, track-level, untargeted, and all-tracks tags.
fn tags_element() -> Vec<u8> {
    // Album-level tags: target type value 50 with no UID targets the whole media.
    let album_tag = master(
        TAG,
        &[
            master(TARGETS, &[uint(TARGET_TYPE_VALUE, 50)]),
            simple_tag("TITLE", "Album Title"),
            simple_tag("ARTIST", "Album Artist"),
        ],
    );

    // Track-level tags targeting track UID 1001.
    let track_tag = master(
        TAG,
        &[
            master(TARGETS, &[uint(TARGET_TYPE_VALUE, 30), uint(TAG_TRACK_UID, TRACK_UID)]),
            simple_tag("TITLE", "Track Title"),
        ],
    );

    // Tag without a Targets element.
    let untargeted_tag = master(TAG, &[simple_tag("COMMENT", "Untargeted comment")]);

    // Tag with an explicit target type name.
    let named_target_tag = master(
        TAG,
        &[
            master(TARGETS, &[uint(TARGET_TYPE_VALUE, 50), string(TARGET_TYPE, "ALBUM")]),
            simple_tag("GENRE", "Rock"),
        ],
    );

    // Tag targeting all tracks. Since only track UID 1001 is referenced by this element, it
    // applies to track 1001.
    let all_tracks_tag = master(
        TAG,
        &[
            master(TARGETS, &[uint(TARGET_TYPE_VALUE, 30), uint(TAG_TRACK_UID, 0)]),
            simple_tag("COMMENT", "All tracks comment"),
        ],
    );

    master(TAGS, &[album_tag, track_tag, untargeted_tag, named_target_tag, all_tracks_tag])
}

type TagView = (String, RawValue, Option<StandardTag>);

fn tag_views(tags: &[Tag]) -> Vec<TagView> {
    tags.iter().map(|tag| (tag.raw.key.clone(), tag.raw.value.clone(), tag.std.clone())).collect()
}

fn media_tags(rev: &MetadataRevision) -> Vec<TagView> {
    tag_views(&rev.media.tags)
}

fn track_tags(rev: &MetadataRevision) -> Vec<(u64, Vec<TagView>)> {
    rev.per_track.iter().map(|track| (track.track_id, tag_views(&track.metadata.tags))).collect()
}

#[test]
fn read_tags_parses_media_and_track_tags() -> Result<(), Box<dyn Error>> {
    let rev = read_tags(&tags_element(), false)?;

    assert_eq!(rev.info.metadata, METADATA_ID_MATROSKA);

    let album_title = "Album Title".to_string();
    let album_artist = "Album Artist".to_string();
    let genre = "Rock".to_string();
    let comment = "Untargeted comment".to_string();

    assert_eq!(
        media_tags(&rev),
        vec![
            (
                "ALBUM@TITLE".to_string(),
                RawValue::from(album_title.as_str()),
                Some(StandardTag::Album(album_title.into())),
            ),
            (
                "ALBUM@ARTIST".to_string(),
                RawValue::from(album_artist.as_str()),
                Some(StandardTag::AlbumArtist(album_artist.into())),
            ),
            (
                "ALBUM@GENRE".to_string(),
                RawValue::from(genre.as_str()),
                Some(StandardTag::Genre(genre.into())),
            ),
            (
                "COMMENT".to_string(),
                RawValue::from(comment.as_str()),
                Some(StandardTag::Comment(comment.into())),
            ),
        ]
    );

    let track_title = "Track Title".to_string();
    let track_comment = "All tracks comment".to_string();

    assert_eq!(
        track_tags(&rev),
        vec![(
            TRACK_UID,
            vec![
                (
                    "TRACK@TITLE".to_string(),
                    RawValue::from(track_title.as_str()),
                    Some(StandardTag::TrackTitle(track_title.into())),
                ),
                (
                    "TRACK@COMMENT".to_string(),
                    RawValue::from(track_comment.as_str()),
                    Some(StandardTag::Comment(track_comment.into())),
                ),
            ],
        )]
    );

    Ok(())
}

#[test]
fn read_tags_uses_video_target_names_when_is_video() -> Result<(), Box<dyn Error>> {
    let tag = master(
        TAG,
        &[master(TARGETS, &[uint(TARGET_TYPE_VALUE, 50)]), simple_tag("TITLE", "Movie Title")],
    );
    let tags = master(TAGS, &[tag]);

    let rev = read_tags(&tags, true)?;

    let title = "Movie Title".to_string();

    assert_eq!(
        media_tags(&rev),
        vec![(
            "MOVIE@TITLE".to_string(),
            RawValue::from(title.as_str()),
            Some(StandardTag::MovieTitle(title.into())),
        )]
    );

    Ok(())
}

#[test]
fn read_tags_rejects_non_tags_element() {
    let info = master(&[0x15, 0x49, 0xA9, 0x66], &[uint(&[0x2A, 0xD7, 0xB1], 1_000_000)]);

    let err = read_tags(&info, false).unwrap_err();

    match err {
        SymphoniaError::DecodeError(msg) => {
            assert!(msg.contains("Tags"), "unexpected message: {msg}")
        }
        other => panic!("expected a decode error, got {other:?}"),
    }
}

#[test]
fn read_tags_rejects_truncated_input() {
    let tags = tags_element();

    for len in 0..tags.len() {
        assert!(
            read_tags(&tags[..len], false).is_err(),
            "truncated Tags of {len} bytes was accepted"
        );
    }
}

// Minimal complete Matroska file used to verify that the standalone parser yields the same
// metadata as `MkvReader` for the same Tags element bytes.

fn build_mkv(tags: &[u8]) -> Vec<u8> {
    let ebml = master(
        &[0x1A, 0x45, 0xDF, 0xA3],
        &[
            uint(&[0x42, 0x86], 1),
            uint(&[0x42, 0xF7], 1),
            uint(&[0x42, 0xF2], 4),
            uint(&[0x42, 0xF3], 8),
            string(&[0x42, 0x82], "matroska"),
            uint(&[0x42, 0x87], 4),
            uint(&[0x42, 0x85], 2),
        ],
    );

    let info = master(
        &[0x15, 0x49, 0xA9, 0x66],
        &[
            uint(&[0x2A, 0xD7, 0xB1], 1_000_000),
            string(&[0x4D, 0x80], "test"),
            string(&[0x57, 0x41], "test"),
        ],
    );

    let audio =
        master(&[0xE1], &[float(&[0xB5], 8000.0), uint(&[0x9F], 1), uint(&[0x62, 0x64], 16)]);

    let track = master(
        &[0xAE],
        &[
            uint(&[0xD7], 1),                 // TrackNumber
            uint(&[0x73, 0xC5], TRACK_UID),   // TrackUID
            uint(&[0x83], 2),                 // TrackType: audio
            string(&[0x86], "A_PCM/INT/LIT"), // CodecID
            audio,
        ],
    );

    let tracks = master(&[0x16, 0x54, 0xAE, 0x6B], &[track]);

    let mut block = vec![0x81]; // track number 1 (vint)
    block.extend_from_slice(&0i16.to_be_bytes());
    block.push(0x80); // keyframe
    block.extend_from_slice(&[0; 4]);
    let simple_block = elem(&[0xA3], &block);
    let cluster = master(&[0x1F, 0x43, 0xB6, 0x75], &[uint(&[0xE7], 0), simple_block]);

    let segment = master(SEGMENT, &[info, tracks, tags.to_vec(), cluster]);

    [ebml, segment].concat()
}

#[test]
fn read_tags_matches_full_mkv_reader() -> Result<(), Box<dyn Error>> {
    let tags = tags_element();

    let standalone = read_tags(&tags, false)?;

    let mss = MediaSourceStream::new(Box::new(Cursor::new(build_mkv(&tags))), Default::default());
    let mut reader = MkvReader::try_new(mss, FormatOptions::default())?;

    let reader_rev = reader
        .metadata()
        .current()
        .expect("full MKV reader did not produce a metadata revision")
        .clone();

    assert_eq!(media_tags(&reader_rev), media_tags(&standalone));
    assert_eq!(track_tags(&reader_rev), track_tags(&standalone));

    Ok(())
}
