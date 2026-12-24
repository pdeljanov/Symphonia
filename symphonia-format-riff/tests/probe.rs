use std::io::Cursor;

use symphonia_core::errors::Error;
use symphonia_core::formats::FormatOptions;
use symphonia_core::formats::probe::{Hint, Probe};
use symphonia_core::io::{MediaSource, MediaSourceStream, ReadOnlySource};
use symphonia_core::meta::MetadataOptions;
use symphonia_format_riff::{AiffReader, WavReader};

fn probe_format(data: Vec<u8>, hint: &Hint, seekable: bool) -> Result<&'static str, Error> {
    let mut probe = Probe::new();
    probe.register_format::<AiffReader<'_>>();
    probe.register_format::<WavReader<'_>>();

    let src: Box<dyn MediaSource> = if seekable {
        Box::new(Cursor::new(data))
    }
    else {
        Box::new(ReadOnlySource::new(Cursor::new(data)))
    };

    let mss = MediaSourceStream::new(src, Default::default());
    let reader = probe.probe(hint, mss, FormatOptions::default(), MetadataOptions::default())?;

    Ok(reader.format_info().short_name)
}

fn assert_unsupported(result: Result<&'static str, Error>) {
    match result {
        Err(Error::Unsupported(_)) => (),
        other => panic!("expected Error::Unsupported, got {other:?}"),
    }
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
fn wav_stream(data: &[u8], declared_data_len: u32) -> Vec<u8> {
    let mut buf = Vec::with_capacity(44 + data.len());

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

    buf
}

/// Builds a minimal AIFF stream (16-bit stereo 44.1 kHz PCM) containing `data`.
fn aiff_stream(data: &[u8]) -> Vec<u8> {
    assert!(data.len() % 4 == 0);

    const COMM_LEN: u32 = 18;
    let ssnd_len = 8 + data.len() as u32;
    let form_len = 4 + (8 + COMM_LEN) + (8 + ssnd_len);

    let mut buf = Vec::with_capacity(form_len as usize + 8);

    buf.extend_from_slice(b"FORM");
    buf.extend_from_slice(&form_len.to_be_bytes());
    buf.extend_from_slice(b"AIFF");
    buf.extend_from_slice(b"COMM");
    buf.extend_from_slice(&COMM_LEN.to_be_bytes());
    buf.extend_from_slice(&2u16.to_be_bytes()); // channels
    buf.extend_from_slice(&((data.len() / 4) as u32).to_be_bytes()); // sample frames
    buf.extend_from_slice(&16u16.to_be_bytes()); // sample size
    buf.extend_from_slice(&[0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0]); // 44100 Hz
    buf.extend_from_slice(b"SSND");
    buf.extend_from_slice(&ssnd_len.to_be_bytes());
    buf.extend_from_slice(&0u32.to_be_bytes()); // offset
    buf.extend_from_slice(&0u32.to_be_bytes()); // block size
    buf.extend_from_slice(data);

    buf
}

fn with_prefix_at(prefix: &[u8], offset: usize, body: &[u8]) -> Vec<u8> {
    assert!(prefix.len() <= offset);

    let mut buf = vec![0u8; offset];
    buf[..prefix.len()].copy_from_slice(prefix);
    buf.extend_from_slice(body);

    buf
}

#[test]
fn wav_at_stream_start_is_probed_as_wave() {
    let data = wav_stream(&pseudo_random_payload(4000), 4000);

    for seekable in [true, false] {
        assert_eq!(probe_format(data.clone(), &Hint::new(), seekable).unwrap(), "wave");
    }
}

#[test]
fn aiff_at_stream_start_is_probed_as_aiff() {
    let data = aiff_stream(&pseudo_random_payload(4000));

    for seekable in [true, false] {
        assert_eq!(probe_format(data.clone(), &Hint::new(), seekable).unwrap(), "aiff");
    }
}

#[test]
fn embedded_wav_header_inside_ape_like_stream_is_rejected() {
    // The reproduction from issue #631: a Monkey's Audio descriptor and header area followed by
    // an embedded 44-byte WAVE header and a payload shorter than the declared PCM length.
    let payload = pseudo_random_payload(180_000);

    for seekable in [true, false] {
        for with_ape_hint in [true, false] {
            let mut buf = Vec::new();
            buf.extend_from_slice(b"MAC \x96\x0f\x00\x00");
            buf.resize(480, 0);
            buf.extend_from_slice(&wav_stream(&payload, 352_800));

            let mut hint = Hint::new();
            if with_ape_hint {
                hint.with_extension("ape");
            }

            assert_unsupported(probe_format(buf, &hint, seekable));
        }
    }
}

#[test]
fn embedded_wav_header_at_non_zero_offset_is_rejected() {
    let wav = wav_stream(&pseudo_random_payload(4000), 4000);

    for offset in [64, 480, 4096] {
        let buf = with_prefix_at(b"MAC \x96\x0f\x00\x00", offset, &wav);
        assert_unsupported(probe_format(buf.clone(), &Hint::new(), true));
        assert_unsupported(probe_format(buf, &Hint::new(), false));
    }
}

#[test]
fn embedded_aiff_header_at_non_zero_offset_is_rejected() {
    let aiff = aiff_stream(&pseudo_random_payload(4096));

    for offset in [64, 480, 4096] {
        let buf = with_prefix_at(b"MAC \x96\x0f\x00\x00", offset, &aiff);
        assert_unsupported(probe_format(buf.clone(), &Hint::new(), true));
        assert_unsupported(probe_format(buf, &Hint::new(), false));
    }
}