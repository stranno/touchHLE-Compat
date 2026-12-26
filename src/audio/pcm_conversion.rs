/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
/// Expand unsigned PCM8 samples already stored at the front of a
/// sufficiently large destination. Interleaved channels are preserved.
pub(crate) fn expand_u8_to_s16le(output: &mut [u8], samples: usize) {
    assert!(samples <= output.len() / 2);
    for i in (0..samples).rev() {
        let signed = (i16::from(output[i]) - 128) * 256;
        output[2 * i..2 * i + 2].copy_from_slice(&signed.to_le_bytes());
    }
}

/// Number of complete frames in source PCM, regardless of the client format.
pub(crate) fn file_length_frames(bytes: u64, source_bytes_per_frame: u32) -> Option<i64> {
    i64::try_from(bytes.checked_div(u64::from(source_bytes_per_frame))?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frame_length_uses_source_format_not_client_format() {
        assert_eq!(file_length_frames(11025, 1), Some(11025)); // PCM8 mono
        assert_eq!(file_length_frames(22050, 2), Some(11025)); // PCM16 mono
        assert_eq!(file_length_frames(44100, 4), Some(11025)); // PCM16 stereo
        assert_eq!(file_length_frames(7, 4), Some(1));
        assert_eq!(file_length_frames(0, 1), Some(0));
        assert_eq!(file_length_frames(100, 0), None);
        assert_eq!(file_length_frames(u64::MAX, 1), None);
    }
    #[test]
    fn endpoints_silence_and_order() {
        let mut dest = [0, 127, 128, 129, 255, 0, 0, 0, 0, 0];
        expand_u8_to_s16le(&mut dest, 5);
        let samples: Vec<_> = dest.chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        assert_eq!(samples, [-32768, -256, 0, 256, 32512]);
    }
    #[test]
    fn partial_read_and_empty_read() {
        let mut dest = [128, 255, 77, 77, 77, 77];
        expand_u8_to_s16le(&mut dest, 2);
        assert_eq!(dest, [0, 0, 0, 127, 77, 77]);
        expand_u8_to_s16le(&mut dest, 0);
        assert_eq!(dest, [0, 0, 0, 127, 77, 77]);
    }
}
