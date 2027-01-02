// Symphonia
// Copyright (c) 2019-2026 The Project Symphonia Developers.
//
// Previous Author: Kostya Shishkov <kostya.shiskov@gmail.com>
//
// This source file includes code originally written for the NihAV
// project. With the author's permission, it has been relicensed for,
// and ported to the Symphonia project.
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use symphonia_core::dsp::mdct::Imdct;

use crate::aac::common::*;
use crate::aac::window::*;

const SHORT_WIN_POINT0: usize = 512 - 64;
const SHORT_WIN_POINT1: usize = 512 + 64;

pub struct Dsp {
    kbd_long_win: [f32; 1024],
    kbd_short_win: [f32; 128],
    sine_long_win: [f32; 1024],
    sine_short_win: [f32; 128],
    imdct_long: Imdct,
    imdct_short: Imdct,
    pcm_long: [f32; 2048],
    pcm_short: [f32; 1152],
}

impl Dsp {
    pub fn new() -> Self {
        let mut kbd_long_win: [f32; 1024] = [0.0; 1024];
        let mut kbd_short_win: [f32; 128] = [0.0; 128];
        generate_window(WindowType::KaiserBessel(4.0), 1.0, 1024, true, &mut kbd_long_win);
        generate_window(WindowType::KaiserBessel(6.0), 1.0, 128, true, &mut kbd_short_win);
        let mut sine_long_win: [f32; 1024] = [0.0; 1024];
        let mut sine_short_win: [f32; 128] = [0.0; 128];
        generate_window(WindowType::Sine, 1.0, 1024, true, &mut sine_long_win);
        generate_window(WindowType::Sine, 1.0, 128, true, &mut sine_short_win);

        Self {
            kbd_long_win,
            kbd_short_win,
            sine_long_win,
            sine_short_win,
            imdct_long: Imdct::new_scaled(1024, 1.0 / 2048.0),
            imdct_short: Imdct::new_scaled(128, 1.0 / 256.0),
            pcm_long: [0.0; 2048],
            pcm_short: [0.0; 1152],
        }
    }

    #[allow(clippy::cognitive_complexity)]
    pub fn synth(
        &mut self,
        coeffs: &[f32; 1024],
        delay: &mut [f32; 1024],
        seq: u8,
        window_shape: bool,
        prev_window_shape: bool,
        dst: &mut [f32],
    ) {
        let (long_win, short_win) = match window_shape {
            true => (&self.kbd_long_win, &self.kbd_short_win),
            false => (&self.sine_long_win, &self.sine_short_win),
        };

        let (prev_long_win, prev_short_win) = match prev_window_shape {
            true => (&self.kbd_long_win, &self.kbd_short_win),
            false => (&self.sine_long_win, &self.sine_short_win),
        };

        // Inverse MDCT
        if seq != EIGHT_SHORT_SEQUENCE {
            self.imdct_long.imdct(coeffs, &mut self.pcm_long);
        }
        else {
            for (ain, aout) in coeffs.chunks_exact(128).zip(self.pcm_long.chunks_exact_mut(256)) {
                self.imdct_short.imdct(ain, aout);
            }

            // Zero the eight short sequence buffer.
            self.pcm_short.fill(0.0);

            // ESP32-PATCH: indexed loops rewritten as slice zips
            // (LLVM Xtensa ICE on the range-index forms; see workspace
            // Cargo.toml [patch.crates-io] note). Semantics unchanged.
            for (w, src) in self.pcm_long.chunks_exact(256).enumerate() {
                let (src_lo, src_hi) = src.split_at(128);
                let dst = &mut self.pcm_short[w * 128..w * 128 + 256];
                let (dst_lo, dst_hi) = dst.split_at_mut(128);
                if w > 0 {
                    for ((d, s), win) in dst_lo.iter_mut().zip(src_lo.iter()).zip(short_win.iter()) {
                        *d += s * win;
                    }
                    for ((d, s), win) in dst_hi.iter_mut().zip(src_hi.iter()).zip(short_win.iter().rev()) {
                        *d += s * win;
                    }
                }
                else {
                    for ((d, s), win) in dst_lo.iter_mut().zip(src_lo.iter()).zip(prev_short_win.iter()) {
                        *d = s * win;
                    }
                    for ((d, s), win) in dst_hi.iter_mut().zip(src_hi.iter()).zip(short_win.iter().rev()) {
                        *d = s * win;
                    }
                }
            }
        }

        // Output new audio samples.
        // ESP32-PATCH: slice zips instead of indexed range loops (ICE).
        match seq {
            ONLY_LONG_SEQUENCE | LONG_START_SEQUENCE => {
                for (((d, dl), (p, w))) in dst
                    .iter_mut()
                    .zip(delay.iter())
                    .zip(self.pcm_long.iter().zip(prev_long_win.iter()))
                {
                    *d = *dl + (p * w);
                }
            }
            EIGHT_SHORT_SEQUENCE => {
                dst[..SHORT_WIN_POINT0].copy_from_slice(&delay[..SHORT_WIN_POINT0]);

                for ((d, dl), ps) in dst[SHORT_WIN_POINT0..1024]
                    .iter_mut()
                    .zip(delay[SHORT_WIN_POINT0..1024].iter())
                    .zip(self.pcm_short.iter())
                {
                    *d = *dl + *ps;
                }
            }
            LONG_STOP_SEQUENCE => {
                dst[..SHORT_WIN_POINT0].copy_from_slice(&delay[..SHORT_WIN_POINT0]);

                for (((d, dl), pl), ws) in dst[SHORT_WIN_POINT0..SHORT_WIN_POINT1]
                    .iter_mut()
                    .zip(delay[SHORT_WIN_POINT0..SHORT_WIN_POINT1].iter())
                    .zip(self.pcm_long[SHORT_WIN_POINT0..SHORT_WIN_POINT1].iter())
                    .zip(prev_short_win.iter())
                {
                    *d = *dl + pl * ws;
                }
                for ((d, dl), pl) in dst[SHORT_WIN_POINT1..1024]
                    .iter_mut()
                    .zip(delay[SHORT_WIN_POINT1..1024].iter())
                    .zip(self.pcm_long[SHORT_WIN_POINT1..1024].iter())
                {
                    *d = *dl + *pl;
                }
            }
            _ => unreachable!(),
        };

        // Save delay for overlap.
        // ESP32-PATCH: slice zips instead of indexed range loops (ICE).
        match seq {
            ONLY_LONG_SEQUENCE | LONG_STOP_SEQUENCE => {
                for ((d, p), w) in delay
                    .iter_mut()
                    .zip(self.pcm_long[1024..].iter())
                    .zip(long_win.iter().rev())
                {
                    *d = p * w;
                }
            }
            EIGHT_SHORT_SEQUENCE => {
                // Last part is already windowed.
                delay[..SHORT_WIN_POINT1]
                    .copy_from_slice(&self.pcm_short[512 + 64..512 + 64 + SHORT_WIN_POINT1]);

                delay[SHORT_WIN_POINT1..].fill(0.0);
            }
            LONG_START_SEQUENCE => {
                delay[..SHORT_WIN_POINT0]
                    .copy_from_slice(&self.pcm_long[1024..(SHORT_WIN_POINT0 + 1024)]);

                for ((d, p), w) in delay[SHORT_WIN_POINT0..SHORT_WIN_POINT1]
                    .iter_mut()
                    .zip(self.pcm_long[(SHORT_WIN_POINT0 + 1024)..(SHORT_WIN_POINT1 + 1024)].iter())
                    .zip(short_win.iter().rev())
                {
                    *d = p * w;
                }

                delay[SHORT_WIN_POINT1..].fill(0.0);
            }
            _ => unreachable!(),
        };
    }
}
