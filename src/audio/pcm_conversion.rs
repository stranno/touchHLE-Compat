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

#[cfg(test)]
mod tests {
    use super::*;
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
