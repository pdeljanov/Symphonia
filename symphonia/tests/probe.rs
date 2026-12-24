#![cfg(all(feature = "wav", feature = "id3v2"))]

use std::io::Cursor;

use symphonia::core::errors::Error;
use symphonia::core::formats::FormatOptions;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::{MediaSource, MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;

fn probe_short_name(data: Vec<u8>, hint: &Hint, seekable: bool) -> Result<&'static str, Error> {
    let src: Box<dyn MediaSource> = if seekable {
        Box::new(Cursor::new(data))
    }
    else {
        Box::new(ReadOnlySource::new(Cursor::new(data)))
    };

    let mss = MediaSourceStream::new(src, Default::default());
    let reader = symphonia::default::get_probe().probe(
        hint,
        mss,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;

    Ok(reader.format_info().short_name)
}

fn pseudo_random_payload(len: usize) -> Vec<u8> {
    let mut state: u32 = 0x1234_5678;
    let mut out = Vec::with_capacity(len);

    for _ in 0..len {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        out.push((state & 0xff) as u8);
    }

    out
}

/// Builds a canonical 44-byte WAVE header (16-bit stereo 44.1 kHz PCM) followed by `data`.
fn append_wav(buf: &mut Vec<u8>, data: &[u8], declared_data_len: u32) {
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&declared_data_len.wrapping_add(36).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&2u16.to_le_bytes()); // stereo
    buf.extend_from_slice(&44100u32.to_le_bytes());
    buf.extend_from_slice(&176400u32.to_le_bytes());
    buf.extend_from_slice(&4u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&declared_data_len.to_le_bytes());
    buf.extend_from_slice(data);
}

#[test]
fn ape_with_embedded_wav_header_is_rejected() {
    // The exact reproduction from issue #631.
    for seekable in [true, false] {
        for with_ape_hint in [true, false] {
            let mut buf = Vec::new();
            buf.extend_from_slice(b"MAC \x96\x0f\x00\x00"); // Monkey's Audio v3990 magic
            buf.resize(480, 0); // descriptor + header + seek table
            append_wav(&mut buf, &pseudo_random_payload(180_000), 352_800);

            let mut hint = Hint::new();
            if with_ape_hint {
                hint.with_extension("ape");
            }

            match probe_short_name(buf, &hint, seekable) {
                Err(Error::Unsupported(_)) => (),
                other => panic!("expected Error::Unsupported, got {other:?}"),
            }
        }
    }
}

#[test]
fn id3v2_prefixed_wav_is_still_probed() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"ID3\x04\x00\x00\x00\x00\x00\x00"); // ID3v2.4 tag with no frames
    append_wav(&mut buf, &pseudo_random_payload(4000), 4000);

    assert_eq!(probe_short_name(buf, &Hint::new(), true).unwrap(), "wave");
}

#[test]
fn junk_prefixed_wav_is_rejected_with_default_probe() {
    let mut buf = b"unknown container header".to_vec();
    buf.resize(256, 0);
    append_wav(&mut buf, &pseudo_random_payload(4000), 4000);

    match probe_short_name(buf, &Hint::new(), true) {
        Err(Error::Unsupported(_)) => (),
        other => panic!("expected Error::Unsupported, got {other:?}"),
    }
}

#[cfg(feature = "aiff")]
#[test]
fn embedded_aiff_header_is_rejected() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"MAC \x96\x0f\x00\x00");
    buf.resize(64, 0);

    let data = pseudo_random_payload(4096);
    let comm_len: u32 = 18;
    let ssnd_len: u32 = 8 + data.len() as u32;
    let form_len: u32 = 4 + (8 + comm_len) + (8 + ssnd_len);

    buf.extend_from_slice(b"FORM");
    buf.extend_from_slice(&form_len.to_be_bytes());
    buf.extend_from_slice(b"AIFF");
    buf.extend_from_slice(b"COMM");
    buf.extend_from_slice(&comm_len.to_be_bytes());
    buf.extend_from_slice(&2u16.to_be_bytes());
    buf.extend_from_slice(&((data.len() / 4) as u32).to_be_bytes());
    buf.extend_from_slice(&16u16.to_be_bytes());
    buf.extend_from_slice(&[0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]); // 44100 Hz
    buf.extend_from_slice(b"SSND");
    buf.extend_from_slice(&ssnd_len.to_be_bytes());
    buf.extend_from_slice(&0u32.to_be_bytes());
    buf.extend_from_slice(&0u32.to_be_bytes());
    buf.extend_from_slice(&data);

    for seekable in [true, false] {
        match probe_short_name(buf.clone(), &Hint::new(), seekable) {
            Err(Error::Unsupported(_)) => (),
            other => panic!("expected Error::Unsupported, got {other:?}"),
        }
    }
}

#[cfg(feature = "mp3")]
#[test]
fn junk_prefixed_mp3_is_still_probed() {
    // A single MPEG-1 Layer III frame (128 kbps, 44.1 kHz, stereo) is 417 bytes.
    let mut frame = vec![0u8; 417];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);

    let mut buf = b"leading junk bytes".to_vec();
    buf.extend_from_slice(&frame);
    buf.extend_from_slice(&frame);

    assert_eq!(probe_short_name(buf.clone(), &Hint::new(), true).unwrap(), "mp3");
    assert_eq!(probe_short_name(buf, &Hint::new(), false).unwrap(), "mp3");
}