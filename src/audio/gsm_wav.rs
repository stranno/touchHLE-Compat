/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Decode WAVE_FORMAT_GSM610 (Microsoft WAV49), a mono stream of two
//! GSM 06.10 frames per 65-byte block. Keep the sample rate from the WAV
//! header: legacy apps also use this codec for non-8-kHz effects.

use super::symphonia_formats::SymphoniaDecodedToPcm;
use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

const GSM610: u16 = 0x0031;
const BLOCK_BYTES: usize = 65;
const FRAME_SAMPLES: usize = 160;
const BLOCK_SAMPLES: usize = 2 * FRAME_SAMPLES;
const GSM_OPT_WAV49: c_int = 4;

extern "C" {
    fn gsm_create() -> *mut c_void;
    fn gsm_destroy(state: *mut c_void);
    fn gsm_option(state: *mut c_void, option: c_int, value: *mut c_int) -> c_int;
    fn gsm_decode(state: *mut c_void, input: *mut u8, output: *mut i16) -> c_int;
}

struct Decoder(NonNull<c_void>);

impl Decoder {
    fn new() -> Result<Self, ()> {
        let state = Self(NonNull::new(unsafe { gsm_create() }).ok_or(())?);
        let mut wav49 = 1;
        if unsafe { gsm_option(state.0.as_ptr(), GSM_OPT_WAV49, &mut wav49) } < 0 {
            return Err(());
        }
        Ok(state)
    }

    fn decode_block(&mut self, data: &[u8], pcm: &mut [i16; BLOCK_SAMPLES]) -> Result<(), ()> {
        // libgsm takes a mutable input pointer. Give it a private copy and
        // preserve its state across both frames and all subsequent blocks.
        let mut block: [u8; BLOCK_BYTES] = data.try_into().map_err(|_| ())?;
        unsafe {
            if gsm_decode(self.0.as_ptr(), block.as_mut_ptr(), pcm.as_mut_ptr()) != 0
                || gsm_decode(
                    self.0.as_ptr(),
                    block.as_mut_ptr().add(33),
                    pcm.as_mut_ptr().add(FRAME_SAMPLES),
                ) != 0
            {
                return Err(());
            }
        }
        Ok(())
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { gsm_destroy(self.0.as_ptr()) };
    }
}

fn read_u16(data: &[u8], pos: usize) -> Option<u16> {
    Some(u16::from_le_bytes(data.get(pos..pos + 2)?.try_into().ok()?))
}

fn read_u32(data: &[u8], pos: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(pos..pos + 4)?.try_into().ok()?))
}

pub(super) fn decode(bytes: &[u8]) -> Result<SymphoniaDecodedToPcm, ()> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(());
    }

    // Walk chunks rather than assuming fmt/fact/data are adjacent. LIST,
    // JUNK, and other metadata chunks can appear between them.
    let end = (read_u32(bytes, 4).ok_or(())? as usize)
        .checked_add(8)
        .ok_or(())?;
    if end < 12 || end > bytes.len() {
        return Err(());
    }
    let mut fmt = None;
    let mut fact = None;
    let mut data = None;
    let mut pos = 12usize;
    while pos < end {
        let header_end = pos.checked_add(8).ok_or(())?;
        if header_end > end {
            return Err(());
        }
        let size = read_u32(bytes, pos + 4).ok_or(())? as usize;
        let chunk_end = header_end.checked_add(size).ok_or(())?;
        if chunk_end > end {
            return Err(());
        }
        let chunk = &bytes[header_end..chunk_end];
        match &bytes[pos..pos + 4] {
            b"fmt " => {
                if read_u16(chunk, 0) != Some(GSM610) {
                    return Err(());
                }
                fmt = Some(chunk);
            }
            b"fact" => fact = Some(read_u32(chunk, 0).ok_or(())? as usize),
            b"data" => data = Some(chunk),
            _ => {}
        }
        pos = chunk_end.checked_add(size & 1).ok_or(())?;
        // Some files omit padding on their last chunk.
        if pos > end && chunk_end != end {
            return Err(());
        }
    }

    let fmt = fmt.ok_or(())?;
    let rate = read_u32(fmt, 4).ok_or(())?;
    if rate == 0
        || read_u16(fmt, 2) != Some(1)
        || read_u16(fmt, 12) != Some(BLOCK_BYTES as u16)
        || read_u16(fmt, 16).unwrap_or(0) < 2
        || read_u16(fmt, 18) != Some(BLOCK_SAMPLES as u16)
    {
        return Err(());
    }

    let data = data.ok_or(())?;
    if data.len() % BLOCK_BYTES != 0 {
        return Err(());
    }
    let available = (data.len() / BLOCK_BYTES).checked_mul(BLOCK_SAMPLES).ok_or(())?;
    let frames = fact.unwrap_or(available);
    if frames > available {
        return Err(());
    }

    let mut decoder = Decoder::new()?;
    let mut output = Vec::new();
    output.try_reserve_exact(frames.checked_mul(2).ok_or(())?).map_err(|_| ())?;
    let mut remaining = frames;
    for block in data.chunks_exact(BLOCK_BYTES) {
        if remaining == 0 {
            break;
        }
        let mut pcm = [0i16; BLOCK_SAMPLES];
        decoder.decode_block(block, &mut pcm)?;
        let count = remaining.min(BLOCK_SAMPLES);
        for sample in &pcm[..count] {
            output.extend_from_slice(&sample.to_le_bytes());
        }
        remaining -= count;
    }

    Ok(SymphoniaDecodedToPcm {
        bytes: output,
        sample_rate: rate,
        channels: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(wave: &mut Vec<u8>, id: &[u8; 4], bytes: &[u8]) {
        wave.extend_from_slice(id);
        wave.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        wave.extend_from_slice(bytes);
        if bytes.len() % 2 != 0 {
            wave.push(0);
        }
    }

    // A synthetic zero-packed GSM block, not audio taken from any app.
    fn wav(fact_frames: u32, payload_size: usize) -> Vec<u8> {
        let mut wave = b"RIFF\0\0\0\0WAVE".to_vec();
        let fmt = [
            0x31, 0, 1, 0, 0x44, 0xac, 0, 0, 0xfd, 0x22, 0, 0,
            65, 0, 0, 0, 2, 0, 0x40, 1,
        ];
        chunk(&mut wave, b"fmt ", &fmt);
        chunk(&mut wave, b"fact", &fact_frames.to_le_bytes());
        chunk(&mut wave, b"JUNK", &[1, 2, 3]);
        chunk(&mut wave, b"data", &vec![0; payload_size]);
        let riff_size = (wave.len() - 8) as u32;
        wave[4..8].copy_from_slice(&riff_size.to_le_bytes());
        wave
    }

    #[test]
    fn decoder_preserves_rate_and_fact_count() {
        let pcm = decode(&wav(638, 2 * BLOCK_BYTES)).unwrap();
        assert_eq!(pcm.sample_rate, 44100);
        assert_eq!(pcm.channels, 1);
        assert_eq!(pcm.bytes.len(), 638 * 2);
        let samples: Vec<i16> = pcm
            .bytes
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        // Fixed-point reference values from libgsm for the synthetic blocks,
        // including the first samples after the block boundary.
        assert_eq!(&samples[..8], &[-56, -56, -64, -120, -120, -128, -184, -184]);
        assert_eq!(&samples[320..324], &[-3240, -2936, -3288, -2968]);
    }

    #[test]
    fn decoder_rejects_malformed_wav() {
        assert!(decode(&wav(321, BLOCK_BYTES)).is_err());
        assert!(decode(&wav(318, BLOCK_BYTES - 1)).is_err());
        let mut data = wav(318, BLOCK_BYTES);
        data.pop();
        assert!(decode(&data).is_err());
        let mut data = wav(318, BLOCK_BYTES);
        data[20] = 1; // PCM, not GSM.
        assert!(decode(&data).is_err());
    }
}
