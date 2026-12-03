// SPDX-License-Identifier: LGPL-2.1-or-later
// Port of FFmpeg 2da55bf libavformat/mov.c: the "old uncompressed audio
// chunk demuxing" of mov_build_index, with the frame sizes that
// mov_parse_stsd_audio, mov_read_stsz and mov_finalize_stsd_codec set, and
// mov_read_packet's packet durations.
// Copyright (c) 2001 Fabrice Bellard; Copyright (c) 2009 Baptiste Coudurier
// (mov.c).
//
// This file is free software; you can redistribute it and/or modify it under
// the terms of the GNU Lesser General Public License as published by the Free
// Software Foundation; either version 2.1, or (at your option) any later version.
// It is distributed WITHOUT ANY WARRANTY; without even the implied warranty
// of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See LICENSE-LGPL.

//! QuickTime sound tables count one entry per sample (`stts` with a single
//! duration of 1) for uncompressed and compressed sound alike: MACE, IMA4,
//! QDesign, GSM and PCM tracks give every sample a 1-byte `stsz` size, which
//! is not the size of anything that can be decoded. FFmpeg's MOV demuxer
//! then builds its index per chunk instead, and so does this demuxer:
//! - frames of `samplesPerPacket` samples and `bytesPerFrame` bytes (sound
//!   description version 1, or the version 2 constants), with the fixed
//!   values of MACE 3:1 (6 samples, 2 bytes per channel), MACE 6:1 (6, 1),
//!   IMA4 (64, 34 per channel), GSM (160, 33) and QCELP (160, 35);
//! - a packet is one frame for frames of 160 samples or more, else as many
//!   whole frames as fit in 1024 samples, or for PCM up to 1024 samples of
//!   the sample size (bits per sample times channels, else the `stsz` size);
//! - packets follow each other in their chunk; dts count samples from 0.
//!
//! FFmpeg's limits hold too: a chunk whose sample count is not a multiple
//! of the frame (but in the last `stsc` entry) or more packets than its
//! count leave the index there, and so does a frame size of 0 or past 1 GiB.

use crate::track::{SampleDescription, SoundV2};

/// `av_get_bits_per_sample` of the codec FFmpeg maps a sound format to,
/// after `mov_parse_stsd_audio`'s bit-depth adjustments; 0 for compressed
/// codecs and those of fewer than 8 bits.
fn pcm_bits(format: &[u8; 4], bits: u16, v2: Option<&SoundV2>) -> u32 {
    match format {
        // `raw ` and `NONE` are unsigned 8-bit, big-endian 16-bit when the
        // entry says 16; format 0 is `raw ` at 8 bits and `twos` at 16.
        b"raw " | b"NONE" => match bits {
            16 => 16,
            _ => 8,
        },
        b"\0\0\0\0" => match bits {
            8 | 16 => u32::from(bits),
            _ => 0,
        },
        b"twos" | b"sowt" => match bits {
            8 => 8,
            24 => 24,
            32 => 32,
            _ => 16,
        },
        b"in24" | b"42ni" => 24,
        b"in32" | b"23ni" | b"fl32" => 32,
        b"fl64" => 64,
        b"alaw" | b"ulaw" => 8,
        b"lpcm" => v2.map_or(0, |v2| v2.const_bits_per_channel),
        _ => 0,
    }
}

/// Fixed `(samples_per_frame, bytes_per_frame)` of QuickTime compressed
/// sound formats whose version-0 sample descriptions carry no frame sizes
/// (FFmpeg's `mov_parse_stsd_audio` / `mov_finalize_stsd_codec`).
pub(crate) fn fixed_frame_unit(d: &SampleDescription) -> Option<(u32, u32)> {
    let channels = u32::from(d.channels.max(1));
    match &d.format {
        b"MAC3" => Some((6, 2 * channels)),
        b"MAC6" => Some((6, channels)),
        b"ima4" => Some((64, 34 * channels)),
        b"agsm" => Some((160, 33)),
        b"Qclp" | b"Qclq" | b"sqcp" => {
            let bpf = d
                .sound_v1
                .map(|v1| v1.bytes_per_frame)
                .filter(|&b| b != 0)
                .unwrap_or(35);
            Some((160, bpf))
        }
        _ => None,
    }
}

/// Bytes per uncompressed PCM / G.711 sample frame for a version-0 or
/// version-2 `lpcm` sound description, following FFmpeg's `pcm_bits`.
pub(crate) fn pcm_frame_bytes(d: &SampleDescription) -> Option<u32> {
    let bits = pcm_bits(&d.format, d.bits_per_sample, d.sound_v2.as_ref());
    (bits >= 8).then(|| (bits / 8).saturating_mul(u32::from(d.channels.max(1))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_bits_follow_ffmpegs_codec_mapping() {
        assert_eq!(pcm_bits(b"twos", 16, None), 16);
        assert_eq!(pcm_bits(b"twos", 8, None), 8);
        assert_eq!(pcm_bits(b"sowt", 24, None), 24);
        assert_eq!(pcm_bits(b"raw ", 8, None), 8);
        assert_eq!(pcm_bits(b"raw ", 16, None), 16);
        assert_eq!(pcm_bits(b"\0\0\0\0", 16, None), 16);
        assert_eq!(pcm_bits(b"\0\0\0\0", 4, None), 0);
        assert_eq!(pcm_bits(b"alaw", 16, None), 8);
        assert_eq!(pcm_bits(b"ima4", 16, None), 0);
        assert_eq!(pcm_bits(b"MAC3", 8, None), 0);
    }
}
