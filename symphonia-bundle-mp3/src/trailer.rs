// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::io;

use symphonia_core::io::{MediaSourceStream, ReadBytes, SeekBuffered};

const TAG_HEADER_SIZE: usize = 32;
const HEADER_FLAGS: u32 = 0xa000_0000;
const NO_FOOTER: u32 = 0x4000_0000;
const READ_ONLY: u32 = 1;
const ALLOWED_FLAGS: u32 = HEADER_FLAGS | NO_FOOTER | READ_ONLY;

/// Skip an APEv2 tag at an MPEG frame boundary so its payload cannot be mistaken for audio.
pub(crate) fn skip_apev2_tag(reader: &mut MediaSourceStream<'_>) -> io::Result<bool> {
    reader.ensure_seekback_buffer(TAG_HEADER_SIZE);
    let position = reader.pos();
    let result = read_apev2_size(reader);
    if let Ok(Some(size)) = result {
        reader.ignore_bytes(size)?;
        return Ok(true);
    }
    reader.seek_buffered(position);

    match result {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        Err(error) => Err(error),
    }
}

fn read_apev2_size(reader: &mut MediaSourceStream<'_>) -> io::Result<Option<u64>> {
    if reader.read_quad_bytes()? != *b"APET"
        || reader.read_quad_bytes()? != *b"AGEX"
        || reader.read_u32()? != 2000
    {
        return Ok(None);
    }

    let size = reader.read_u32()?;
    let _item_count = reader.read_u32()?;
    let flags = reader.read_u32()?;
    let reserved = reader.read_u64()?;

    // The advertised size excludes the header and includes the footer when present.
    let min_size = if flags & NO_FOOTER == 0 { TAG_HEADER_SIZE as u32 } else { 0 };
    let valid = size >= min_size
        && flags & HEADER_FLAGS == HEADER_FLAGS
        && flags & !ALLOWED_FLAGS == 0
        && reserved == 0;
    Ok(valid.then_some(u64::from(size)))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use symphonia_core::formats::{FormatOptions, FormatReader};
    use symphonia_core::io::{MediaSource, ReadOnlySource};

    use super::*;
    use crate::MpaReader;

    fn audio() -> Vec<u8> {
        let mut frame = [0; 417];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
        frame.repeat(3)
    }

    fn apev2_header(flags: u32) -> Vec<u8> {
        let mut tag = b"APETAGEX".to_vec();
        tag.extend(2000u32.to_le_bytes());
        tag.extend(160u32.to_le_bytes());
        tag.extend(1u32.to_le_bytes());
        tag.extend(flags.to_le_bytes());
        tag.extend([0u8; 8]);
        tag
    }

    fn cover_art_tag() -> Vec<u8> {
        let mut tag = apev2_header(HEADER_FLAGS | READ_ONLY);
        tag.extend(102u32.to_le_bytes());
        tag.extend(2u32.to_le_bytes());
        tag.extend(b"COVER ART (FRONT)\0");
        tag.extend(b"\0\xff\xe2\x1b\x1a");
        tag.resize(160, 0);
        tag.extend(apev2_header(0x8000_0000 | READ_ONLY));
        tag
    }

    fn assert_mpeg_packets(bytes: Vec<u8>, count: usize) {
        for seekable in [false, true] {
            let cursor = Cursor::new(bytes.as_slice());
            let source: Box<dyn MediaSource> =
                if seekable { Box::new(cursor) } else { Box::new(ReadOnlySource::new(cursor)) };
            let mut reader = MpaReader::try_new(
                MediaSourceStream::new(source, Default::default()),
                FormatOptions::default(),
            )
            .unwrap();

            for _ in 0..count {
                assert_eq!(reader.next_packet().unwrap().unwrap().data.len(), 417);
            }
            assert!(reader.next_packet().unwrap().is_none());
            assert!(reader.next_packet().unwrap().is_none());
        }
    }

    #[test]
    fn trailing_apev2_payload_is_not_demuxed() {
        let mut tag = cover_art_tag();
        assert_mpeg_packets([audio(), tag.clone()].concat(), 3);
        tag.truncate(145);
        assert_mpeg_packets([audio(), tag].concat(), 3);
    }

    #[test]
    fn complete_apev2_tag_between_mpeg_segments_is_skipped() {
        assert_mpeg_packets([audio(), cover_art_tag(), audio()].concat(), 6);
    }

    #[test]
    fn invalid_apev2_header_does_not_hide_audio() {
        for flags in [0, HEADER_FLAGS | 8] {
            assert_mpeg_packets([audio(), apev2_header(flags), audio()].concat(), 6);
        }
    }
}
