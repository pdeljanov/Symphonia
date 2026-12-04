// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use symphonia_core::{
    audio::{ChannelLabel, Channels, Position},
    errors::{Result, decode_error, unsupported_error},
    io::ReadBytes,
};

const OPUS_MAGIC_SIGNATURE: &[u8] = b"OpusHead";

#[derive(Debug, Default)]
pub struct OpusHead {
    pub version: u8,
    pub channels: Channels,
    pub original_sample_rate: u32,
    pub gain: i16,
    pub pre_skip: u16,
}

impl OpusHead {
    pub fn read<B: ReadBytes>(reader: &mut B, max_version: u8) -> Result<Self> {
        // The first 8 bytes are the magic signature ASCII bytes.
        let mut magic = [0; 8];
        reader.read_buf_exact(&mut magic)?;

        if magic != *OPUS_MAGIC_SIGNATURE {
            return unsupported_error("common (opus): invalid magic signature");
        }

        // The next byte is the encapsulation version. The max version is specified by the caller
        // since it depends on the container format used.
        let version = reader.read_byte()?;
        if version > max_version {
            return decode_error("common (opus): invalid version");
        }

        // The next byte is the number of channels and must not be 0.
        let channel_count = reader.read_byte()?;

        if channel_count == 0 {
            return decode_error("common (opus): invalid channel count");
        }

        // The next 16-bit integer is the pre-skip padding (# of samples at 48kHz to subtract from
        // the OGG granule position to obtain the PCM sample position).
        let pre_skip = reader.read_u16()?;

        // The next 32-bit integer is the sample rate of the original audio.
        let original_sample_rate = reader.read_u32()?;

        // Next, the 16-bit gain value.
        let gain = reader.read_i16()?;

        // The next byte indicates the channel mapping. Most of these values are reserved.
        let channel_mapping = reader.read_byte()?;

        let channels = match channel_mapping {
            // RTP Mapping
            0 if channel_count == 1 => Channels::Positioned(Position::FRONT_LEFT),
            0 if channel_count == 2 => {
                Channels::Positioned(Position::FRONT_LEFT | Position::FRONT_RIGHT)
            }
            // Vorbis Mapping
            1 => Channels::Positioned(match channel_count {
                1 => Position::FRONT_LEFT,
                2 => Position::FRONT_LEFT | Position::FRONT_RIGHT,
                3 => Position::FRONT_LEFT | Position::FRONT_CENTER | Position::FRONT_RIGHT,
                4 => {
                    Position::FRONT_LEFT
                        | Position::FRONT_RIGHT
                        | Position::REAR_LEFT
                        | Position::REAR_RIGHT
                }
                5 => {
                    Position::FRONT_LEFT
                        | Position::FRONT_CENTER
                        | Position::FRONT_RIGHT
                        | Position::REAR_LEFT
                        | Position::REAR_RIGHT
                }
                6 => {
                    Position::FRONT_LEFT
                        | Position::FRONT_CENTER
                        | Position::FRONT_RIGHT
                        | Position::REAR_LEFT
                        | Position::REAR_RIGHT
                        | Position::LFE1
                }
                7 => {
                    Position::FRONT_LEFT
                        | Position::FRONT_CENTER
                        | Position::FRONT_RIGHT
                        | Position::SIDE_LEFT
                        | Position::SIDE_RIGHT
                        | Position::REAR_CENTER
                        | Position::LFE1
                }
                8 => {
                    Position::FRONT_LEFT
                        | Position::FRONT_CENTER
                        | Position::FRONT_RIGHT
                        | Position::SIDE_LEFT
                        | Position::SIDE_RIGHT
                        | Position::REAR_LEFT
                        | Position::REAR_RIGHT
                        | Position::LFE1
                }
                _ => return decode_error("common (opus): invalid vorbis channel mapping"),
            }),
            // Ambisonics mappings (RFC 8486). Family 2 codes each ambisonic channel as its own
            // stream, and family 3 uses a demixing matrix. Both allow (1 + n)^2 ambisonic
            // channels, for an order n of 0 to 14, plus an optional non-diegetic stereo pair.
            2 | 3 => match ambisonics_channels(channel_count) {
                Some(channels) => channels,
                None => return decode_error("common (opus): invalid ambisonics channel count"),
            },
            // Discrete channels with no defined positions (RFC 7845 Section 5.1.1.3).
            255 => Channels::Discrete(u16::from(channel_count)),
            // Reserved, and should NOT be supported for playback.
            _ => return unsupported_error("common (opus): unsupported channel mapping family"),
        };

        Ok(Self { version, channels, gain, original_sample_rate, pre_skip })
    }
}

/// Maps `channel_count` to an Ambisonics `Channels` description (RFC 8486 Sections 3.1 and 3.2):
/// `(1 + n)^2` channels map to `Channels::Ambisonic(n)`, and `(1 + n)^2 + 2` channels append a
/// non-diegetic stereo pair in `Channels::Custom`, for an order `n` of 0 to 14.
fn ambisonics_channels(channel_count: u8) -> Option<Channels> {
    let count = u32::from(channel_count);
    for order in 0u8..=14 {
        let ambisonic_channels = (1 + u32::from(order)) * (1 + u32::from(order));
        if count == ambisonic_channels {
            return Some(Channels::Ambisonic(order));
        }
        if count == ambisonic_channels + 2 {
            let mut labels = Vec::with_capacity(count as usize);
            labels.extend((0..ambisonic_channels as u16).map(ChannelLabel::Ambisonic));
            labels.push(ChannelLabel::Positioned(Position::FRONT_LEFT));
            labels.push(ChannelLabel::Positioned(Position::FRONT_RIGHT));
            return Some(Channels::Custom(labels.into_boxed_slice()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use symphonia_core::io::BufReader;

    use super::*;

    fn make_opus_head(channels: u8, mapping_family: u8) -> [u8; 19] {
        let mut buf = [0u8; 19];
        buf[..8].copy_from_slice(b"OpusHead");
        buf[8] = 1; // version
        buf[9] = channels;
        buf[10..12].copy_from_slice(&312u16.to_le_bytes());
        buf[12..16].copy_from_slice(&48_000u32.to_le_bytes());
        buf[18] = mapping_family;
        buf
    }

    #[test]
    fn test_ambisonics_channel_mapping_families() {
        for family in [2u8, 3u8] {
            for (channels, order) in [(1u8, 0u8), (4, 1), (9, 2), (225, 14)] {
                let data = make_opus_head(channels, family);
                let head = OpusHead::read(&mut BufReader::new(&data), 1).unwrap();
                assert_eq!(head.channels, Channels::Ambisonic(order));
                assert_eq!(head.channels.count(), usize::from(channels));
            }

            for (channels, ambisonic_count) in [(3u8, 1u16), (6, 4), (11, 9), (227, 225)] {
                let data = make_opus_head(channels, family);
                let head = OpusHead::read(&mut BufReader::new(&data), 1).unwrap();
                assert_eq!(head.channels.count(), usize::from(channels));
                match head.channels {
                    Channels::Custom(labels) => {
                        assert_eq!(labels.len(), usize::from(channels));
                        assert_eq!(labels[0], ChannelLabel::Ambisonic(0));
                        assert_eq!(
                            labels[usize::from(ambisonic_count) - 1],
                            ChannelLabel::Ambisonic(ambisonic_count - 1)
                        );
                        assert_eq!(
                            labels[usize::from(ambisonic_count)],
                            ChannelLabel::Positioned(Position::FRONT_LEFT)
                        );
                        assert_eq!(
                            labels[usize::from(ambisonic_count) + 1],
                            ChannelLabel::Positioned(Position::FRONT_RIGHT)
                        );
                    }
                    other => panic!("expected Channels::Custom, got {other:?}"),
                }
            }

            for invalid_channels in [0u8, 2, 5, 7, 226, 228, 255] {
                let data = make_opus_head(invalid_channels, family);
                assert!(OpusHead::read(&mut BufReader::new(&data), 1).is_err());
            }
        }
    }

    #[test]
    fn test_discrete_channel_mapping_family() {
        for channels in [1u8, 3, 12, 255] {
            let data = make_opus_head(channels, 255);
            let head = OpusHead::read(&mut BufReader::new(&data), 1).unwrap();
            assert_eq!(head.channels, Channels::Discrete(u16::from(channels)));
        }

        let zero = make_opus_head(0, 255);
        assert!(OpusHead::read(&mut BufReader::new(&zero), 1).is_err());
    }

    #[test]
    fn test_reserved_channel_mapping_family_rejected() {
        for family in [4u8, 42, 254] {
            let data = make_opus_head(2, family);
            assert!(OpusHead::read(&mut BufReader::new(&data), 1).is_err());
        }
    }
}
