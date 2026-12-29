// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Tests for decoding 32 bits per sample streams with stereo decorrelation.
//!
//! At 32 bits per sample, the side (difference) channel of a Left/Side, Right/Side, or Mid/Side
//! frame requires 33 bits (RFC 9639, Section 9.2.2), and therefore does not fit in an i32.
//!
//! See <https://github.com/pdeljanov/Symphonia/issues/692>.

use symphonia_bundle_flac::FlacDecoder;
use symphonia_core::checksum::{Crc16Ansi, Crc8Ccitt};
use symphonia_core::io::Monitor;
use symphonia_core::codecs::audio::{
    AudioCodecParameters, AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_FLAC,
};
use symphonia_core::packet::Packet;
use symphonia_core::units::{Duration, Timestamp};

/// Bits per sample written to the stream information block and the frame header.
const BITS_PER_SAMPLE: u32 = 32;

/// Number of samples in a test block.
const BLOCK_LEN: usize = 16;

/// Channel assignments as encoded in the frame header.
const CHANNEL_ASSIGNMENT_LEFT_SIDE: u32 = 0b1000;
const CHANNEL_ASSIGNMENT_RIGHT_SIDE: u32 = 0b1001;
const CHANNEL_ASSIGNMENT_MID_SIDE: u32 = 0b1010;

/// An MSB-first bit writer.
struct BitWriter {
    buf: Vec<u8>,
    num_bits: usize,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter { buf: Vec::new(), num_bits: 0 }
    }

    fn write_bit(&mut self, bit: bool) {
        if self.num_bits % 8 == 0 {
            self.buf.push(0);
        }

        if bit {
            let byte = self.buf.len() - 1;
            self.buf[byte] |= 1 << (7 - (self.num_bits % 8));
        }

        self.num_bits += 1;
    }

    /// Writes the low `num_bits` of `value` in big-endian bit order.
    fn write_bits(&mut self, value: u64, num_bits: u32) {
        for i in (0..num_bits).rev() {
            self.write_bit((value >> i) & 1 == 1);
        }
    }

    /// Writes a signed, two's complement, sample.
    fn write_sample(&mut self, sample: i64, num_bits: u32) {
        self.write_bits(sample as u64, num_bits);
    }

    fn align(&mut self) {
        while self.num_bits % 8 != 0 {
            self.write_bit(false);
        }
    }

    /// Gets the bytes written so far. The bit stream must be byte aligned.
    fn bytes(&self) -> &[u8] {
        assert_eq!(self.num_bits % 8, 0, "bit stream is not byte aligned");
        &self.buf
    }

    fn into_bytes(self) -> Vec<u8> {
        self.buf
    }
}

/// Writes a verbatim sub-frame. All samples must fit in `bps` bits. Note that the side channel of a
/// 32 bits per sample stream requires 33 bits.
fn write_verbatim_subframe(bw: &mut BitWriter, samples: &[i64], bps: u32) {
    bw.write_bit(false); // Zero padding bit.
    bw.write_bits(0b000001, 6); // Sub-frame type: verbatim.
    bw.write_bit(false); // No wasted bits per sample.

    for &sample in samples {
        bw.write_sample(sample, bps);
    }
}

/// Writes a sub-frame using a 1st order fixed predictor and Rice coded residuals.
fn write_fixed_subframe(bw: &mut BitWriter, samples: &[i64], bps: u32, rice_param: u32) {
    assert!(rice_param > 0 && rice_param < 15);

    bw.write_bit(false); // Zero padding bit.
    bw.write_bits(0b001000 | 0x1, 6); // Sub-frame type: fixed predictor, order 1.
    bw.write_bit(false); // No wasted bits per sample.

    // The first sample is stored verbatim to warm-up the predictor.
    bw.write_sample(samples[0], bps);

    // The residuals are Rice coded using 4-bit parameters and a single partition.
    bw.write_bits(0b00, 2); // Residual coding method: Rice with 4-bit parameters.
    bw.write_bits(0b0000, 4); // Partition order: 0.
    bw.write_bits(u64::from(rice_param), 4);

    for pair in samples.windows(2) {
        // Zigzag encode the residual, then split it into a unary coded quotient and a remainder.
        let residual = pair[1] - pair[0];
        let zigzag = ((residual << 1) ^ (residual >> 63)) as u64;
        let quotient = zigzag >> rice_param;

        for _ in 0..quotient {
            bw.write_bit(false);
        }
        bw.write_bit(true);

        bw.write_bits(zigzag & ((1 << rice_param) - 1), rice_param);
    }
}

/// Builds a `STREAMINFO` metadata block body for a stereo stream.
fn stream_info() -> Vec<u8> {
    let mut bw = BitWriter::new();

    bw.write_bits(BLOCK_LEN as u64, 16); // Minimum block size.
    bw.write_bits(BLOCK_LEN as u64, 16); // Maximum block size.
    bw.write_bits(0, 24); // Minimum frame size (unknown).
    bw.write_bits(0, 24); // Maximum frame size (unknown).
    bw.write_bits(44100, 20); // Sample rate.
    bw.write_bits(2 - 1, 3); // Channels - 1.
    bw.write_bits(u64::from(BITS_PER_SAMPLE) - 1, 5);
    bw.write_bits(0, 36); // Total samples (unknown).

    for _ in 0..16 {
        bw.write_bits(0, 8); // MD5 (unset).
    }

    bw.into_bytes()
}

/// Builds a single frame with the given channel assignment and stored (not yet decorrelated)
/// channels. Each channel is written using `write_subframe`.
fn frame(
    ch0: &[i64],
    ch1: &[i64],
    bps0: u32,
    bps1: u32,
    channel_assignment: u32,
    write_subframe: impl Fn(&mut BitWriter, &[i64], u32),
) -> Vec<u8> {
    assert_eq!(ch0.len(), BLOCK_LEN);
    assert_eq!(ch1.len(), BLOCK_LEN);

    let mut bw = BitWriter::new();

    bw.write_bits(0b11_1111_1111_1110, 14); // Sync code.
    bw.write_bit(false); // Reserved.
    bw.write_bit(false); // Blocking strategy: fixed block size.
    bw.write_bits(0b0110, 4); // Block size: 8 bits, at the end of the header.
    bw.write_bits(0b1001, 4); // Sample rate: 44.1kHz.
    bw.write_bits(u64::from(channel_assignment), 4);
    bw.write_bits(0b111, 3); // Sample size: 32 bits per sample.
    bw.write_bit(false); // Reserved.
    bw.write_bits(0, 8); // Frame number.
    bw.write_bits(BLOCK_LEN as u64 - 1, 8); // Block size - 1.

    // CRC-8 of the frame header.
    let mut crc8 = Crc8Ccitt::new(0);
    crc8.process_buf_bytes(bw.bytes());
    bw.write_bits(u64::from(crc8.crc()), 8);

    write_subframe(&mut bw, ch0, bps0);
    write_subframe(&mut bw, ch1, bps1);

    // Frame CRC-16.
    bw.align();

    let mut crc16 = Crc16Ansi::new(0);
    crc16.process_buf_bytes(bw.bytes());
    bw.write_bits(u64::from(crc16.crc()), 16);

    bw.into_bytes()
}

/// Decodes a single frame and returns the interleaved samples.
fn decode(frame: &[u8]) -> Vec<i32> {
    let mut params = AudioCodecParameters::new();

    params.for_codec(CODEC_ID_FLAC).with_extra_data(stream_info().into_boxed_slice());

    let mut decoder = FlacDecoder::try_new(&params, &AudioDecoderOptions::default())
        .expect("decoder should be instantiated");

    let packet = Packet::new(
        0,
        Timestamp::ZERO,
        Duration::from(BLOCK_LEN as u64),
        frame.to_vec().into_boxed_slice(),
    );

    let mut samples = Vec::new();

    decoder
        .decode(&packet)
        .expect("frame should decode")
        .copy_to_vec_interleaved::<i32>(&mut samples);

    samples
}

/// Interleaves two channel planes.
fn interleave(left: &[i32], right: &[i32]) -> Vec<i32> {
    left.iter().zip(right).flat_map(|(&l, &r)| [l, r]).collect()
}

/// Left and right channels whose side channel requires 33 bits.
fn extreme_channels() -> (Vec<i32>, Vec<i32>) {
    let left = vec![
        i32::MAX,
        i32::MIN,
        0,
        1,
        -1,
        123456789,
        -987654321,
        i32::MAX,
        i32::MIN,
        2,
        -2,
        1073741824,
        -1073741824,
        42,
        -42,
        i32::MIN,
    ];
    let right = vec![
        i32::MIN,
        i32::MAX,
        0,
        -1,
        1,
        -123456789,
        987654321,
        i32::MIN,
        i32::MAX,
        -2,
        2,
        -1073741824,
        1073741824,
        -42,
        42,
        i32::MAX,
    ];

    (left, right)
}

/// Computes the side (difference) channel, which requires 33 bits at 32 bits per sample.
fn side_channel(left: &[i32], right: &[i32]) -> Vec<i64> {
    left.iter().zip(right).map(|(&l, &r)| i64::from(l) - i64::from(r)).collect()
}

#[test]
fn verify_decode_32bps_left_side() {
    let (left, right) = extreme_channels();
    let left64: Vec<i64> = left.iter().map(|&l| i64::from(l)).collect();

    let frame = frame(
        &left64,
        &side_channel(&left, &right),
        BITS_PER_SAMPLE,
        BITS_PER_SAMPLE + 1,
        CHANNEL_ASSIGNMENT_LEFT_SIDE,
        write_verbatim_subframe,
    );

    assert_eq!(decode(&frame), interleave(&left, &right));
}

#[test]
fn verify_decode_32bps_mid_side() {
    let (left, right) = extreme_channels();

    let mid: Vec<i64> =
        left.iter().zip(&right).map(|(&l, &r)| (i64::from(l) + i64::from(r)) >> 1).collect();

    let frame = frame(
        &mid,
        &side_channel(&left, &right),
        BITS_PER_SAMPLE,
        BITS_PER_SAMPLE + 1,
        CHANNEL_ASSIGNMENT_MID_SIDE,
        write_verbatim_subframe,
    );

    assert_eq!(decode(&frame), interleave(&left, &right));
}

#[test]
fn verify_decode_32bps_right_side() {
    let (left, right) = extreme_channels();
    let right64: Vec<i64> = right.iter().map(|&r| i64::from(r)).collect();

    let frame = frame(
        &side_channel(&left, &right),
        &right64,
        BITS_PER_SAMPLE + 1,
        BITS_PER_SAMPLE,
        CHANNEL_ASSIGNMENT_RIGHT_SIDE,
        write_verbatim_subframe,
    );

    assert_eq!(decode(&frame), interleave(&left, &right));
}

#[test]
fn verify_decode_32bps_mid_side_fixed_linear() {
    // A side channel that increases by one every sample is 33 bits wide, and has a residual of 1
    // for every sample after the warm-up sample.
    let mid: Vec<i64> = (0..BLOCK_LEN as i64).map(|i| i - 8).collect();
    let side: Vec<i64> = (0..BLOCK_LEN as i64).map(|i| 4_294_967_280 + i).collect();

    let frame = frame(
        &mid,
        &side,
        BITS_PER_SAMPLE,
        BITS_PER_SAMPLE + 1,
        CHANNEL_ASSIGNMENT_MID_SIDE,
        |bw, samples, bps| write_fixed_subframe(bw, samples, bps, 1),
    );

    // Restore the left and right channels from the mid and side channels.
    let (left, right): (Vec<i32>, Vec<i32>) = mid
        .iter()
        .zip(&side)
        .map(|(&m, &s)| {
            let mid = (m << 1) | (s & 1);

            (((mid + s) >> 1) as i32, ((mid - s) >> 1) as i32)
        })
        .unzip();

    assert_eq!(decode(&frame), interleave(&left, &right));
}
