// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use symphonia_core::errors::{Result, decode_error};
use symphonia_core::io::{
    ReadBitsRtl,
    vlc::{BitOrder, Codebook, CodebookBuilder, Entry32x32},
};

use super::common::*;

/// As defined in section 9.2.2 of the Vorbis I specification.
///
/// `float32_unpack` is intended to translate the packed binary representation of a Vorbis
/// codebook float value into the representation used by the decoder for floating point numbers.
#[inline(always)]
fn float32_unpack(x: u32) -> f32 {
    let mantissa = x & 0x1fffff;
    let sign = x & 0x80000000;
    let exponent = (x & 0x7fe00000) >> 21;
    let value = (mantissa as f32) * 2.0f32.powi(exponent as i32 - 788);
    if sign == 0 { value } else { -value }
}

/// As defined in section 9.2.3 of the Vorbis I specification.
///
/// The return value for this function is defined to be ’the greatest integer value for which the
/// return value to the power of `dimensions` is less than or equal to `entries`.
#[inline(always)]
fn lookup1_values(entries: u32, dimensions: u16) -> u32 {
    // Prevent division by 0.
    if dimensions == 0 {
        return 0;
    }

    // (value ^ dimensions) <= entries
    // [(value ^ dimensions) ^ (1 / dimensions)] = lower[entries ^ (1 / dimensions)]
    // value = lower[entries ^ (1 / dimensions)]
    let value = (entries as f32).powf(1.0f32 / f32::from(dimensions)).floor() as u32;

    assert!(value.pow(u32::from(dimensions)) <= entries);

    value
}

/// As defined in section 3.2.1 of the Vorbis I specification.
fn unpack_vq_lookup_type1(
    multiplicands: &[u16],
    min_value: f32,
    delta_value: f32,
    sequence_p: bool,
    codebook_entries: u32,
    codebook_dimensions: u16,
    lookup_values: u32,
) -> Result<Vec<f32>> {
    let mut vq_lookup = try_zeroed_f32(codebook_entries as usize * codebook_dimensions as usize)?;

    for (v, value_vector) in vq_lookup.chunks_exact_mut(codebook_dimensions as usize).enumerate() {
        let lookup_offset = v as u32;

        let mut last = 0.0;
        let mut index_divisor = 1;

        for value in value_vector.iter_mut() {
            let multiplicand_offset = ((lookup_offset / index_divisor) % lookup_values) as usize;

            *value = f32::from(multiplicands[multiplicand_offset]) * delta_value + min_value + last;

            if sequence_p {
                last = *value;
            }

            index_divisor *= lookup_values;
        }
    }

    Ok(vq_lookup)
}

/// As defined in section 3.2.1 of the Vorbis I specification.
fn unpack_vq_lookup_type2(
    multiplicands: &[u16],
    min_value: f32,
    delta_value: f32,
    sequence_p: bool,
    codebook_entries: u32,
    codebook_dimensions: u16,
) -> Result<Vec<f32>> {
    let mut vq_lookup = try_zeroed_f32(codebook_entries as usize * codebook_dimensions as usize)?;

    for (lookup_offset, value_vector) in
        vq_lookup.chunks_exact_mut(codebook_dimensions as usize).enumerate()
    {
        let mut last = 0.0;
        let offset = lookup_offset * codebook_dimensions as usize;

        for (offset, value) in (offset..).zip(value_vector.iter_mut()) {
            *value = f32::from(multiplicands[offset]) * delta_value + min_value + last;

            if sequence_p {
                last = *value;
            }
        }
    }

    Ok(vq_lookup)
}

fn synthesize_codewords(code_lens: &[u8]) -> Result<Vec<u32>> {
    // This codeword generation algorithm works by maintaining a table of the next valid codeword for
    // each codeword length.
    //
    // Consider a huffman tree. Each level of the tree correlates to a specific length of codeword.
    // For example, given a leaf node at level 2 of the huffman tree, that codeword would be 2 bits
    // long. Therefore, the table being maintained contains the codeword that would identify the next
    // available left-most node in the huffman tree at a given level. Therefore, this table can be
    // interrogated to get the next codeword in a simple lookup and the tree will fill-out in the
    // canonical order.
    //
    // Note however that, after selecting a codeword, C, of length N, all codewords of length > N
    // cannot use C as a prefix anymore. Therefore, all table entries for codeword lengths > N must
    // be updated such that these codewords are skipped over. Likewise, the table must be updated for
    // lengths < N to account for jumping between nodes.
    //
    // This algorithm is a modified version of the one found in the Vorbis reference implementation.
    let mut codewords = try_with_capacity::<u32>(code_lens.len())?;

    let mut next_codeword = [0u32; 33];

    for &len in code_lens.iter() {
        // The Vorbis I specification limits codewords to 32 bits.
        if len > 32 {
            return decode_error("vorbis: codebook codeword length exceeds 32 bits");
        }

        // Zero length codewords are invalid and ignored.
        if len == 0 {
            continue;
        }

        // The codeword length, N.
        let codeword_len = usize::from(len);

        // The selected codeword, C.
        let codeword = next_codeword[codeword_len];

        if len < 32 && (codeword >> len) > 0 {
            return decode_error("vorbis: codebook overspecified");
        }

        for i in (1..codeword_len + 1).rev() {
            // If the least significant bit (LSb) of the next codeword for codewords of length N
            // toggles from 1 to 0, that indicates the next-least-LSb will toggle. This means that
            // the next codeword will branch off a new parent node. Therefore, the next codeword for
            // codewords of length N will use the next codeword for codewords of length N-1 as its
            // prefix.
            if next_codeword[i] & 1 == 1 {
                if i == 1 {
                    next_codeword[1] += 1;
                }
                else {
                    next_codeword[i] = next_codeword[i - 1] << 1;
                }
                break;
            }

            // Otherwise, simply increment the next codeword for codewords of length N by 1. Iterate
            // again since there is now 1 branch dangling off the parent node. The parent must now be
            // incremented updated in the same way.
            next_codeword[i] += 1;
        }

        // Given a codeword, C, of length N bits, the codeword is a leaf on the tree and cannot have
        // any branches. Otherwise, another codeword would have C as its prefix and that is not
        // allowed. Therefore, if the next codeword for codewords of length N+1 uses codeword C as a
        // prefix, then the next codeword for codewords of length N+1 must be modified to branch off
        // the next codeword of length N instead. Then this modification must be propagated down the
        // tree in a similar pattern. In this way, all next codewords for codewords of lengths > N
        // that would've used C as a prefix are skipped over and can't be selected regardless of the
        // length of the next codeword.
        let branch = next_codeword[codeword_len];

        for (i, next) in next_codeword[codeword_len..].iter_mut().enumerate().skip(1) {
            // If the next codeword for this length of codewords is using the selected codeword, C,
            // as a prefix, move it to the next branch.
            if *next == codeword << i {
                *next = branch << i;
            }
            else {
                break;
            }
        }

        // Push the codeword.
        codewords.push(codeword);
    }

    // Check that the tree is fully specified and complete. This means that the next codeword for
    // codes of length 1 to 32, inclusive, are saturated.
    let is_underspecified =
        next_codeword.iter().enumerate().skip(1).any(|(i, &c)| c & (u32::MAX >> (32 - i)) != 0);

    if is_underspecified {
        return decode_error("vorbis: codebook underspecified");
    }

    Ok(codewords)
}

/// The maximum number of bytes that all codebooks in a setup header may use, combined.
///
/// A setup header may contain up to 256 codebooks. A few bits of the setup header can expand into
/// a codebook that needs hundreds of megabytes for its entries, VQ lookup table, and decoding
/// table, so without a combined limit a tiny stream could force many gigabytes of allocations.
/// Setup headers written by libvorbis need less than 2 MB, so 16 MiB leaves an 8x margin while
/// staying bounded on memory-constrained devices.
const MAX_TOTAL_CODEBOOK_BYTES: usize = 16 * 1024 * 1024;

/// Tracks cumulative bytes allocated across all codebooks in a setup header.
///
/// Temporary per-codebook buffers (such as `code_lens`, `code_values`, `code_words`, and
/// `multiplicands`) are charged and not refunded when `VorbisCodebook::read` returns, so the
/// budget is strictly conservative with respect to live retained memory.
pub(crate) struct CodebookBudget {
    remaining: usize,
}

impl CodebookBudget {
    pub(crate) fn new() -> Self {
        CodebookBudget { remaining: MAX_TOTAL_CODEBOOK_BYTES }
    }

    fn remaining(&self) -> usize {
        self.remaining
    }

    /// Consumes `bytes` from the budget, or returns an error if the budget would be exceeded.
    fn consume(&mut self, bytes: usize) -> Result<()> {
        match self.remaining.checked_sub(bytes) {
            Some(remaining) => {
                self.remaining = remaining;
                Ok(())
            }
            None => decode_error("vorbis: codebooks exceed the memory limit"),
        }
    }
}

/// Allocates an empty vector with capacity for `len` elements, or returns an error if the
/// allocation fails.
fn try_with_capacity<T>(len: usize) -> Result<Vec<T>> {
    let mut vec = Vec::new();
    if vec.try_reserve_exact(len).is_err() {
        return decode_error("vorbis: codebook allocation failed");
    }
    Ok(vec)
}

/// Allocates a vector of `len` zeros, or returns an error if the allocation fails.
fn try_zeroed_f32(len: usize) -> Result<Vec<f32>> {
    let mut vec = try_with_capacity(len)?;
    vec.resize(len, 0.0);
    Ok(vec)
}

pub struct VorbisCodebook {
    codebook: Codebook<Entry32x32>,
    dimensions: u16,
    vq_vec: Option<Vec<f32>>,
}

impl VorbisCodebook {
    pub fn read<B: ReadBitsRtl>(bs: &mut B, budget: &mut CodebookBudget) -> Result<Self> {
        // Verify codebook synchronization word.
        let sync = bs.read_bits_leq32(24)?;

        if sync != 0x564342 {
            return decode_error("vorbis: invalid codebook sync");
        }

        // Read codebook number of dimensions and entries.
        let codebook_dimensions = bs.read_bits_leq32(16)? as u16;
        let codebook_entries = bs.read_bits_leq32(24)?;

        // The codebook dimensions cannot be 0 for VQ codebooks.
        if codebook_dimensions == 0 {
            return decode_error("vorbis: codebook dimenion cannot be 0");
        }

        // Limit the size of codebooks to something reasonable. This limits should never be seen in
        // any real bitstream. These limits, together, limit the in-memory size of a VQ codebook to
        // 16MB. A scalar codebook is limited to 512kB.
        if codebook_dimensions > 32 {
            return decode_error("vorbis: codebook dimension is too large (report this)");
        }
        if codebook_entries > 128 * 1024 {
            return decode_error("vorbis: codebook entries too large (report this)");
        }

        // Account for the per-entry codeword lengths, values, and synthesized codewords.
        budget.consume(codebook_entries as usize * (size_of::<u8>() + 2 * size_of::<u32>()))?;

        // Ordered flag.
        let is_length_ordered = bs.read_bool()?;

        let mut code_lens = try_with_capacity::<u8>(codebook_entries as usize)?;
        let mut code_values = try_with_capacity::<u32>(codebook_entries as usize)?;

        if !is_length_ordered {
            // Codeword list is not length ordered.
            let is_sparse = bs.read_bool()?;

            if is_sparse {
                // Sparsely packed codeword entry list.
                for entry in 0..codebook_entries {
                    let is_used = bs.read_bool()?;

                    // The codeword list is sparse. Only populate entries that are used.
                    if is_used {
                        let code_len = bs.read_bits_leq32(5)? as u8 + 1;

                        code_lens.push(code_len);
                        code_values.push(entry);
                    }
                }
            }
            else {
                // Densely packed codeword entry list.
                for _ in 0..codebook_entries {
                    let code_len = bs.read_bits_leq32(5)? as u8 + 1;
                    code_lens.push(code_len)
                }

                // The codeword list is not sparse. Populate all values.
                code_values.extend(0..codebook_entries);
            }
        }
        else {
            // Codeword list is length ordered.
            let mut cur_entry = 0;
            let mut cur_len = bs.read_bits_leq32(5)? + 1;

            loop {
                if cur_len > 32 {
                    return decode_error("vorbis: codebook codeword length exceeds 32 bits");
                }

                let num_bits = if codebook_entries > cur_entry {
                    ilog(codebook_entries - cur_entry)
                }
                else {
                    0
                };

                let num = bs.read_bits_leq32(num_bits)?;

                if num > codebook_entries - cur_entry {
                    return decode_error("vorbis: invalid codebook");
                }

                code_lens.extend(std::iter::repeat_n(cur_len as u8, num as usize));

                cur_len += 1;
                cur_entry += num;

                if cur_entry == codebook_entries {
                    break;
                }
            }

            // The codeword list is not sparse. Populate all values.
            code_values.extend(0..cur_entry);
        }

        // Single-entry codebooks are technically invalid because the minimum possible codeword
        // length is 1 which requires two entries. If only one entry is provided, then the codebook
        // will contain an entry for codeword 0b0 but not for codeword 0b1. However, per the
        // Vorbis I specification, errata 20150226, this special-case must be supported by decoding
        // both codewords to the same value. Detect single-entry codebooks and add a duplicate entry
        // such that both codewords will yield the same value and the codebook will be fully
        // specified. Do not support single-entry codebooks for codeword lengths > 1.
        if code_lens.len() == 1 && code_lens[0] == 1 {
            code_lens.push(code_lens[0]);
            code_values.push(code_values[0]);
        }

        // Read and unpack vector quantization (VQ) lookup table.
        let lookup_type = bs.read_bits_leq32(4)?;

        let vq_vec = match lookup_type & 0xf {
            0 => None,
            1 | 2 => {
                let min_value = float32_unpack(bs.read_bits_leq32(32)?);
                let delta_value = float32_unpack(bs.read_bits_leq32(32)?);
                let value_bits = bs.read_bits_leq32(4)? + 1;
                let sequence_p = bs.read_bool()?;

                // Lookup type is either 1 or 2 as per outer match.
                let lookup_values = match lookup_type {
                    1 => lookup1_values(codebook_entries, codebook_dimensions),
                    2 => codebook_entries * u32::from(codebook_dimensions),
                    _ => unreachable!(),
                };

                // Account for the multiplicands and the unpacked VQ lookup table.
                let vq_lookup_len = codebook_entries as usize * codebook_dimensions as usize;
                budget.consume(
                    lookup_values as usize * size_of::<u16>() + vq_lookup_len * size_of::<f32>(),
                )?;

                // Grow `multiplicands` lazily up to `lookup_values` so a truncated header fails on
                // EOF without eagerly allocating the full vector.
                const INITIAL_MULTIPLICANDS_CAP: usize = 4096;
                let lookup_values_usize = lookup_values as usize;
                let mut multiplicands =
                    try_with_capacity::<u16>(lookup_values_usize.min(INITIAL_MULTIPLICANDS_CAP))?;

                for _ in 0..lookup_values_usize {
                    let value = bs.read_bits_leq32(value_bits)? as u16;
                    if multiplicands.len() == multiplicands.capacity() {
                        let remaining = lookup_values_usize - multiplicands.len();
                        let grow =
                            remaining.min(multiplicands.capacity().max(INITIAL_MULTIPLICANDS_CAP));
                        if multiplicands.try_reserve_exact(grow).is_err() {
                            return decode_error("vorbis: codebook allocation failed");
                        }
                    }
                    multiplicands.push(value);
                }

                let vq_lookup = match lookup_type {
                    1 => unpack_vq_lookup_type1(
                        &multiplicands,
                        min_value,
                        delta_value,
                        sequence_p,
                        codebook_entries,
                        codebook_dimensions,
                        lookup_values,
                    )?,
                    2 => unpack_vq_lookup_type2(
                        &multiplicands,
                        min_value,
                        delta_value,
                        sequence_p,
                        codebook_entries,
                        codebook_dimensions,
                    )?,
                    _ => unreachable!(),
                };

                Some(vq_lookup)
            }
            _ => return decode_error("vorbis: invalid codeword lookup type"),
        };

        // Generate a canonical list of codewords given the set of codeword lengths.
        let code_words = synthesize_codewords(&code_lens)?;

        // Read in 4-8 bit-wide blocks.
        let bits_per_read = code_lens.iter().max().copied().unwrap_or(0).clamp(4, 8);

        // Finally, generate the codebook with a reverse (LSb) bit order, bounded by the remaining
        // setup header memory budget.
        let mut builder = CodebookBuilder::new(BitOrder::Reverse);
        builder.bits_per_read(bits_per_read);
        builder.max_table_bytes(budget.remaining());

        let codebook = match builder.make::<Entry32x32>(&code_words, &code_lens, &code_values) {
            Ok(codebook) => codebook,
            Err(err) if err.kind() == std::io::ErrorKind::OutOfMemory => {
                return decode_error("vorbis: codebooks exceed the memory limit");
            }
            Err(err) => return Err(err.into()),
        };

        budget.consume(codebook.table_bytes())?;

        Ok(VorbisCodebook { codebook, dimensions: codebook_dimensions, vq_vec })
    }

    #[inline(always)]
    pub fn read_scalar<B: ReadBitsRtl>(&self, bs: &mut B) -> Result<u32> {
        // An entry in a scalar codebook is just the value.
        Ok(bs.read_codebook(&self.codebook)?.0)
    }

    #[inline(always)]
    pub fn read_vq<B: ReadBitsRtl>(&self, bs: &mut B) -> Result<&[f32]> {
        // An entry in a VQ codebook is the index of the VQ vector.
        let entry = bs.read_codebook(&self.codebook)?.0;

        if let Some(vq) = &self.vq_vec {
            let dim = self.dimensions as usize;
            let start = dim * entry as usize;

            Ok(&vq[start..start + dim])
        }
        else {
            decode_error("vorbis: not a vq codebook")
        }
    }

    #[inline(always)]
    pub fn dimensions(&self) -> u16 {
        self.dimensions
    }
}

#[cfg(test)]
mod tests {
    use symphonia_core::errors::{Error, Result};
    use symphonia_core::io::BitReaderRtl;

    use super::{CodebookBudget, VorbisCodebook, ilog, lookup1_values, synthesize_codewords};

    #[test]
    fn verify_ilog() {
        assert_eq!(ilog(0), 0);
        assert_eq!(ilog(1), 1);
        assert_eq!(ilog(2), 2);
        assert_eq!(ilog(3), 2);
        assert_eq!(ilog(4), 3);
        assert_eq!(ilog(7), 3);
    }

    fn naive_lookup1_values(entries: u32, dimensions: u16) -> u32 {
        let mut x = 1u32;

        // If dimensions is 0, then the only acceptable value for entries is 0 because 0 ^ 0 = 1.
        if dimensions > 0 {
            loop {
                // Since entries is 24-bit, an overflow of u32 will by definition exceed the number
                // of entries.
                let Some(x_pow) = x.checked_pow(u32::from(dimensions))
                else {
                    break;
                };

                if x_pow > entries {
                    break;
                }
                x += 1;
            }
        }

        x - 1
    }

    #[test]
    fn verify_lookup1_values() {
        assert_eq!(lookup1_values(0, 0), naive_lookup1_values(0, 1));
        assert_eq!(lookup1_values(1, 0), naive_lookup1_values(1, 0));
        assert_eq!(lookup1_values(0, 1), naive_lookup1_values(0, 1));
        assert_eq!(lookup1_values(1, 1), naive_lookup1_values(1, 1));
        assert_eq!(lookup1_values(361, 2), naive_lookup1_values(361, 2));
        assert_eq!(lookup1_values(361, 2), naive_lookup1_values(361, 2));
        assert_eq!(lookup1_values(560, 3), naive_lookup1_values(560, 3));
        assert_eq!(lookup1_values(3, 950), naive_lookup1_values(3, 950));
        assert_eq!(lookup1_values(0xffff, 0xff), naive_lookup1_values(0xffff, 0xff));
        assert_eq!(lookup1_values(0, u16::MAX), naive_lookup1_values(0, u16::MAX));
        assert_eq!(lookup1_values(1, u16::MAX), naive_lookup1_values(1, u16::MAX));
        assert_eq!(lookup1_values(0xff_ffff, u16::MAX), naive_lookup1_values(0xff_ffff, u16::MAX));
    }

    #[test]
    fn verify_synthesize_codewords() {
        const CODEWORD_LENGTHS: &[u8] = &[2, 4, 4, 4, 4, 2, 3, 3];
        const EXPECTED_CODEWORDS: &[u32] = &[0, 0x4, 0x5, 0x6, 0x7, 0x2, 0x6, 0x7];
        let codewords = synthesize_codewords(CODEWORD_LENGTHS).unwrap();
        assert_eq!(&codewords, EXPECTED_CODEWORDS);
    }

    #[test]
    fn verify_synthesize_codewords_overspecified() {
        // These codebooks are overspecified and shouldn't panic.
        assert!(synthesize_codewords(&[1, 1, 1]).is_err());
        assert!(synthesize_codewords(&[1, 1, 32]).is_err());
    }

    /// Packs values into bytes least-significant bit first, the order in which Vorbis headers are
    /// read.
    #[derive(Default)]
    struct BitWriterRtl {
        buf: Vec<u8>,
        num_bits: usize,
    }

    impl BitWriterRtl {
        fn write(&mut self, value: u32, num_bits: u32) {
            for i in 0..num_bits {
                if self.num_bits % 8 == 0 {
                    self.buf.push(0);
                }
                if (value >> i) & 1 == 1 {
                    *self.buf.last_mut().unwrap() |= 1 << (self.num_bits % 8);
                }
                self.num_bits += 1;
            }
        }
    }

    /// Writes a length-ordered codebook starting at `start_len` with `counts[i]` codewords of
    /// length `start_len + i`.
    fn write_length_ordered_codebook(
        bw: &mut BitWriterRtl,
        dimensions: u16,
        start_len: u32,
        counts: &[u32],
        lookup_type: u32,
    ) {
        let entries: u32 = counts.iter().sum();
        bw.write(0x564342, 24); // Sync pattern.
        bw.write(u32::from(dimensions), 16);
        bw.write(entries, 24);
        bw.write(1, 1); // Length-ordered.
        bw.write(start_len - 1, 5);

        let mut cur_entry = 0u32;
        for &num in counts {
            bw.write(num, ilog(entries - cur_entry));
            cur_entry += num;
        }

        bw.write(lookup_type, 4);
        if lookup_type == 1 || lookup_type == 2 {
            bw.write(0, 32); // Minimum value.
            bw.write(0, 32); // Delta value.
            bw.write(0, 4); // Value bits minus 1.
            bw.write(0, 1); // Sequence flag.

            if lookup_type == 1 {
                for _ in 0..lookup1_values(entries, dimensions) {
                    bw.write(0, 1); // Multiplicand.
                }
            }
        }
    }

    fn is_memory_limit_error<T>(result: &Result<T>) -> bool {
        matches!(result, Err(Error::DecodeError(msg)) if msg.contains("memory limit"))
    }

    #[test]
    fn verify_read_small_codebook() {
        // A densely packed scalar codebook using the codeword lengths of the canonical codewords in
        // verify_synthesize_codewords.
        const CODEWORD_LENGTHS: &[u8] = &[2, 4, 4, 4, 4, 2, 3, 3];

        let mut bw = BitWriterRtl::default();
        bw.write(0x564342, 24); // Sync pattern.
        bw.write(1, 16); // Dimensions.
        bw.write(CODEWORD_LENGTHS.len() as u32, 24); // Entries.
        bw.write(0, 1); // Not length-ordered.
        bw.write(0, 1); // Not sparse.
        for &len in CODEWORD_LENGTHS {
            bw.write(u32::from(len) - 1, 5);
        }
        bw.write(0, 4); // Lookup type 0.

        // The codewords of entries 5, 6, and 1, written most-significant bit first.
        for (code, len) in [(0b10, 2), (0b110, 3), (0b0100, 4)] {
            for i in (0..len).rev() {
                bw.write(code >> i, 1);
            }
        }

        let mut bs = BitReaderRtl::new(&bw.buf);
        let codebook = VorbisCodebook::read(&mut bs, &mut CodebookBudget::new()).unwrap();

        assert_eq!(codebook.dimensions(), 1);
        assert_eq!(codebook.read_scalar(&mut bs).unwrap(), 5);
        assert_eq!(codebook.read_scalar(&mut bs).unwrap(), 6);
        assert_eq!(codebook.read_scalar(&mut bs).unwrap(), 1);
    }

    #[test]
    fn verify_codebooks_exceeding_memory_limit_rejected() {
        // Each codebook is within the per-codebook limits, but needs about 9 MiB, mostly for its VQ
        // lookup table. Together, two codebooks exceed the 16 MiB setup-header budget.
        const NUM_CODEBOOKS: usize = 4;

        let mut bw = BitWriterRtl::default();
        for _ in 0..NUM_CODEBOOKS {
            write_length_ordered_codebook(&mut bw, 32, 16, &[65536], 1);
        }

        let mut bs = BitReaderRtl::new(&bw.buf);
        let mut budget = CodebookBudget::new();

        // A single codebook fits within the memory limit.
        assert!(VorbisCodebook::read(&mut bs, &mut budget).is_ok());

        // The second codebook exceeds the shared budget.
        let result = (1..NUM_CODEBOOKS)
            .try_for_each(|_| VorbisCodebook::read(&mut bs, &mut budget).map(|_| ()));

        assert!(is_memory_limit_error(&result));
    }

    #[test]
    fn verify_type2_vq_codebook_exceeding_memory_limit_rejected() {
        // A single lookup type 2 VQ codebook of 131072 x 32 entries needs 24 MiB for multiplicands
        // and unpacked VQ floats, exceeding the 16 MiB budget before reading any multiplicands.
        let mut bw = BitWriterRtl::default();
        write_length_ordered_codebook(&mut bw, 32, 17, &[131072], 2);

        let mut bs = BitReaderRtl::new(&bw.buf);
        let result = VorbisCodebook::read(&mut bs, &mut CodebookBudget::new());

        assert!(is_memory_limit_error(&result));
    }

    #[test]
    fn verify_truncated_type2_vq_codebook_fails_on_eof() {
        // A truncated lookup type 2 header that fits in the budget fails with UnexpectedEof without
        // eagerly allocating the full multiplicands vector.
        let mut bw = BitWriterRtl::default();
        write_length_ordered_codebook(&mut bw, 16, 16, &[65536], 2);

        let mut bs = BitReaderRtl::new(&bw.buf);
        let result = VorbisCodebook::read(&mut bs, &mut CodebookBudget::new());

        assert!(matches!(result, Err(Error::IoError(_))));
    }

    #[test]
    fn verify_codebook_decoding_table_exceeding_memory_limit_rejected() {
        // A codebook of 2^17 17-bit codewords needs a decoding table of over 100 MiB.
        let mut bw = BitWriterRtl::default();
        write_length_ordered_codebook(&mut bw, 1, 17, &[131072], 0);

        let mut bs = BitReaderRtl::new(&bw.buf);
        let result = VorbisCodebook::read(&mut bs, &mut CodebookBudget::new());

        assert!(is_memory_limit_error(&result));
    }

    #[test]
    fn verify_deep_mixed_length_codebook_exceeding_memory_limit_rejected() {
        // Complete 25-bit mixed-length codebook: 255/2^8 + 224/2^16 + 16384/2^25 = 1, requiring
        // 1 + 1 + 32 + 8192 = 8226 LUT blocks (> 16 MiB).
        const COUNTS: &[u32] = &[255, 0, 0, 0, 0, 0, 0, 0, 224, 0, 0, 0, 0, 0, 0, 0, 0, 16384];

        let mut bw = BitWriterRtl::default();
        write_length_ordered_codebook(&mut bw, 1, 8, COUNTS, 0);

        let mut bs = BitReaderRtl::new(&bw.buf);
        let result = VorbisCodebook::read(&mut bs, &mut CodebookBudget::new());

        assert!(is_memory_limit_error(&result));
    }

    #[test]
    fn verify_non_power_of_two_lut_budget_boundary() {
        // Complete 17-bit mixed codebook: 252/2^8 + 2048/2^17 = 1, requiring 1029 LUT blocks
        // (~2.03 MiB each). Seven copies fit in 16 MiB; the eighth exceeds it.
        const COUNTS: &[u32] = &[252, 0, 0, 0, 0, 0, 0, 0, 0, 2048];

        let mut bw = BitWriterRtl::default();
        for _ in 0..8 {
            write_length_ordered_codebook(&mut bw, 1, 8, COUNTS, 0);
        }

        let mut bs = BitReaderRtl::new(&bw.buf);
        let mut budget = CodebookBudget::new();

        for _ in 0..7 {
            assert!(VorbisCodebook::read(&mut bs, &mut budget).is_ok());
        }
        assert!(is_memory_limit_error(&VorbisCodebook::read(&mut bs, &mut budget)));
    }

    #[test]
    fn verify_length_ordered_run_overflow_rejected() {
        // A length-ordered run whose count exceeds the remaining entries must return DecodeError.
        let mut bw = BitWriterRtl::default();
        bw.write(0x564342, 24); // Sync pattern.
        bw.write(1, 16); // Dimensions.
        bw.write(4, 24); // Entries.
        bw.write(1, 1); // Length-ordered.
        bw.write(0, 5); // Start len = 1.
        bw.write(7, ilog(4)); // 7 > 4 entries.

        let mut bs = BitReaderRtl::new(&bw.buf);
        assert!(matches!(
            VorbisCodebook::read(&mut bs, &mut CodebookBudget::new()),
            Err(Error::DecodeError(_))
        ));
    }
}
