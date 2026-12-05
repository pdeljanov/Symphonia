// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io::Cursor;

use symphonia_core::io::MediaSourceStream;
use symphonia_core::meta::{MetadataOptions, MetadataReader, MetadataSideData};
use symphonia_metadata::id3v2::Id3v2Reader;

fn syncsafe(mut value: usize) -> [u8; 4] {
    let mut bytes = [0; 4];

    for byte in bytes.iter_mut().rev() {
        *byte = (value & 0x7f) as u8;
        value >>= 7;
    }

    bytes
}

/// Build an ID3v2.3 tag containing a linear chain of `CTOC` frames.
fn ctoc_chain(len: usize) -> Vec<u8> {
    let mut frames = Vec::new();

    for i in 0..len {
        let mut content = Vec::new();
        content.extend_from_slice(format!("T{i}").as_bytes());
        content.push(0);
        // Only the first table of contents is top-level.
        content.push(if i == 0 { 0x02 } else { 0x00 });

        if i + 1 < len {
            content.push(1);
            content.extend_from_slice(format!("T{}", i + 1).as_bytes());
            content.push(0);
        }
        else {
            content.push(0);
        }

        frames.extend_from_slice(b"CTOC");
        frames.extend_from_slice(&(content.len() as u32).to_be_bytes());
        frames.extend_from_slice(&[0, 0]);
        frames.extend_from_slice(&content);
    }

    let mut tag = Vec::new();
    tag.extend_from_slice(b"ID3");
    // Version 2.3.0, no flags.
    tag.extend_from_slice(&[3, 0, 0]);
    tag.extend_from_slice(&syncsafe(frames.len()));
    tag.extend_from_slice(&frames);
    tag
}

fn read_chapters(tag: Vec<u8>) -> bool {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(tag)), Default::default());
    let mut reader =
        Id3v2Reader::try_new(mss, MetadataOptions::default()).expect("valid id3v2 reader");
    let metadata = reader.read_all().expect("valid metadata");

    metadata.side_data.iter().any(|data| matches!(data, MetadataSideData::Chapters(_)))
}

#[test]
fn shallow_ctoc_chain_builds_chapters() {
    assert!(read_chapters(ctoc_chain(4)));
}

#[test]
fn deep_ctoc_chain_does_not_overflow_the_stack() {
    // A linear chain this long used to recurse once per table of contents and overflow the stack.
    assert!(!read_chapters(ctoc_chain(200_000)));
}
