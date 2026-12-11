use std::io::Cursor;

use symphonia_codec_pcm::PcmDecoder;
use symphonia_core::audio::conv::ConvertibleSample;
use symphonia_core::audio::{ChannelLabel, Channels, Position};
use symphonia_core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia_core::errors::{Error, Result};
use symphonia_core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia_core::io::MediaSourceStream;
use symphonia_format_riff::WavReader;

const SUBTYPE_PCM: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];
const SUBTYPE_IEEE_FLOAT: [u8; 16] = [
    0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71,
];

/// All 18 speaker positions defined for the WAVE channel mask.
const ALL_WAVE_SPEAKERS: u32 = 0x3ffff;

const NUM_FRAMES: usize = 64;

/// Build a WAVE_FORMAT_EXTENSIBLE file from interleaved sample bytes.
fn make_wav_ext(
    num_channels: u16,
    bits_per_sample: u16,
    channel_mask: u32,
    sub_format: [u8; 16],
    data: &[u8],
) -> Vec<u8> {
    let sample_rate = 48_000u32;
    let block_align = num_channels * (bits_per_sample / 8);
    let byte_rate = sample_rate * u32::from(block_align);

    let mut fmt = Vec::new();
    fmt.extend_from_slice(&0xfffeu16.to_le_bytes());
    fmt.extend_from_slice(&num_channels.to_le_bytes());
    fmt.extend_from_slice(&sample_rate.to_le_bytes());
    fmt.extend_from_slice(&byte_rate.to_le_bytes());
    fmt.extend_from_slice(&block_align.to_le_bytes());
    fmt.extend_from_slice(&bits_per_sample.to_le_bytes());
    fmt.extend_from_slice(&22u16.to_le_bytes());
    fmt.extend_from_slice(&bits_per_sample.to_le_bytes());
    fmt.extend_from_slice(&channel_mask.to_le_bytes());
    fmt.extend_from_slice(&sub_format);

    let mut file = Vec::new();
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(4 + 8 + fmt.len() as u32 + 8 + data.len() as u32).to_le_bytes());
    file.extend_from_slice(b"WAVE");
    file.extend_from_slice(b"fmt ");
    file.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
    file.extend_from_slice(&fmt);
    file.extend_from_slice(b"data");
    file.extend_from_slice(&(data.len() as u32).to_le_bytes());
    file.extend_from_slice(data);
    file
}

/// A sample value unique to each channel and frame, so any channel swap or misalignment shows.
fn sample_s16(ch: usize, frame: usize) -> i16 {
    let value = (1000 * (ch + 1) + frame) as i16;
    if frame % 2 == 0 { value } else { -value }
}

fn sample_f32(ch: usize, frame: usize) -> f32 {
    let value = (ch + 1) as f32 / 32.0 + frame as f32 / 4096.0;
    if frame % 2 == 0 { value } else { -value }
}

fn make_s16_data(num_channels: usize) -> Vec<u8> {
    (0..NUM_FRAMES)
        .flat_map(|f| (0..num_channels).map(move |c| sample_s16(c, f)))
        .flat_map(i16::to_le_bytes)
        .collect()
}

fn make_f32_data(num_channels: usize) -> Vec<u8> {
    (0..NUM_FRAMES)
        .flat_map(|f| (0..num_channels).map(move |c| sample_f32(c, f)))
        .flat_map(f32::to_le_bytes)
        .collect()
}

/// Read the file, returning the channels of the track and the decoded planes.
fn decode<S: ConvertibleSample>(file: Vec<u8>) -> Result<(Channels, Vec<Vec<S>>)> {
    let mss = MediaSourceStream::new(Box::new(Cursor::new(file)), Default::default());
    let mut reader = WavReader::try_new(mss, FormatOptions::default())?;

    let params = reader
        .default_track(TrackType::Audio)
        .and_then(|track| track.codec_params.as_ref())
        .and_then(|params| params.audio())
        .cloned()
        .ok_or(Error::DecodeError("no audio track"))?;
    let channels = params.channels.clone().ok_or(Error::DecodeError("no channels"))?;

    let mut decoder = PcmDecoder::try_new(&params, &AudioDecoderOptions::default())?;

    let mut planes: Vec<Vec<S>> = vec![Vec::new(); channels.count()];
    while let Some(packet) = reader.next_packet()? {
        let buf = decoder.decode(&packet)?;
        let mut packet_planes = Vec::new();
        buf.copy_to_vecs_planar::<S>(&mut packet_planes);
        assert_eq!(packet_planes.len(), planes.len());
        for (plane, samples) in planes.iter_mut().zip(packet_planes) {
            plane.extend(samples);
        }
    }

    Ok((channels, planes))
}

/// The labels expected for a 24 channel file with all 18 speaker positions in the mask.
fn expected_24_channel_labels() -> Channels {
    let positioned = Position::from_bits_truncate(u64::from(ALL_WAVE_SPEAKERS));
    let labels: Vec<ChannelLabel> = positioned
        .iter()
        .map(ChannelLabel::Positioned)
        .chain((0..6).map(ChannelLabel::Discrete))
        .collect();
    Channels::Custom(labels.into_boxed_slice())
}

fn assert_s16_planes(planes: &[Vec<i16>], num_channels: usize) {
    assert_eq!(planes.len(), num_channels);
    for (c, plane) in planes.iter().enumerate() {
        let expected: Vec<i16> = (0..NUM_FRAMES).map(|f| sample_s16(c, f)).collect();
        assert_eq!(plane, &expected, "channel {c}");
    }
}

#[test]
fn wav_ext_24_channels_pcm_more_channels_than_speaker_positions() {
    let file = make_wav_ext(24, 16, ALL_WAVE_SPEAKERS, SUBTYPE_PCM, &make_s16_data(24));
    let (channels, planes) = decode::<i16>(file).unwrap();

    // The 18 channels in the mask keep their speaker positions, the 6 remaining channels have no
    // position.
    assert_eq!(channels, expected_24_channel_labels());
    assert_s16_planes(&planes, 24);
}

#[test]
fn wav_ext_24_channels_float_more_channels_than_speaker_positions() {
    let file = make_wav_ext(24, 32, ALL_WAVE_SPEAKERS, SUBTYPE_IEEE_FLOAT, &make_f32_data(24));
    let (channels, planes) = decode::<f32>(file).unwrap();

    assert_eq!(channels, expected_24_channel_labels());
    assert_eq!(planes.len(), 24);
    for (c, plane) in planes.iter().enumerate() {
        let expected: Vec<u32> = (0..NUM_FRAMES).map(|f| sample_f32(c, f).to_bits()).collect();
        let actual: Vec<u32> = plane.iter().map(|s| s.to_bits()).collect();
        assert_eq!(actual, expected, "channel {c}");
    }
}

#[test]
fn wav_ext_24_channels_partial_mask() {
    // Front left, front right and LFE only: the other 21 channels have no position.
    let mask = 0b1011;
    let file = make_wav_ext(24, 16, mask, SUBTYPE_PCM, &make_s16_data(24));
    let (channels, planes) = decode::<i16>(file).unwrap();

    let labels: Vec<ChannelLabel> = [Position::FRONT_LEFT, Position::FRONT_RIGHT, Position::LFE1]
        .into_iter()
        .map(ChannelLabel::Positioned)
        .chain((0..21).map(ChannelLabel::Discrete))
        .collect();
    assert_eq!(channels, Channels::Custom(labels.into_boxed_slice()));
    assert_s16_planes(&planes, 24);
}

#[test]
fn wav_ext_24_channels_zero_mask() {
    // No speaker positions at all: every channel is discrete.
    let file = make_wav_ext(24, 16, 0, SUBTYPE_PCM, &make_s16_data(24));
    let (channels, planes) = decode::<i16>(file).unwrap();

    assert_eq!(channels, Channels::Discrete(24));
    assert_s16_planes(&planes, 24);
}

#[test]
fn wav_ext_stereo_and_5_1_unchanged() {
    let stereo = Position::FRONT_LEFT | Position::FRONT_RIGHT;
    let file = make_wav_ext(2, 16, stereo.bits() as u32, SUBTYPE_PCM, &make_s16_data(2));
    let (channels, planes) = decode::<i16>(file).unwrap();
    assert_eq!(channels, Channels::Positioned(stereo));
    assert_s16_planes(&planes, 2);

    let surround = Position::FRONT_LEFT
        | Position::FRONT_RIGHT
        | Position::FRONT_CENTER
        | Position::LFE1
        | Position::REAR_LEFT
        | Position::REAR_RIGHT;
    let file = make_wav_ext(6, 16, surround.bits() as u32, SUBTYPE_PCM, &make_s16_data(6));
    let (channels, planes) = decode::<i16>(file).unwrap();
    assert_eq!(channels, Channels::Positioned(surround));
    assert_s16_planes(&planes, 6);
}

#[test]
fn wav_ext_18_channels_zero_mask_unchanged() {
    // Up-to 18 channels, a zero mask is still mapped to the first speaker positions.
    let file = make_wav_ext(18, 16, 0, SUBTYPE_PCM, &make_s16_data(18));
    let (channels, planes) = decode::<i16>(file).unwrap();

    let all = Position::from_bits_truncate(u64::from(ALL_WAVE_SPEAKERS));
    assert_eq!(channels, Channels::Positioned(all));
    assert_s16_planes(&planes, 18);
}
