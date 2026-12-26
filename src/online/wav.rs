//! Packs speech into a WAV file in memory. Nothing is written to disk.

/// A file of one channel with 16 bits a sample, which every service reads.
pub fn encode(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    const BYTES_PER_SAMPLE: u32 = 2;
    let data = samples.len() as u32 * BYTES_PER_SAMPLE;
    let mut file = Vec::with_capacity(44 + data as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + data).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    // The length of what follows in this part, then 1 for plain samples.
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    // One channel.
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&sample_rate.to_le_bytes());
    file.extend_from_slice(&(sample_rate * BYTES_PER_SAMPLE).to_le_bytes());
    file.extend_from_slice(&(BYTES_PER_SAMPLE as u16).to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        let sample = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_says_what_is_in_it() {
        let file = encode(&[0.0, 0.5, -0.5, 1.0, -1.0, 7.0], 16_000);
        assert_eq!(file.len(), 44 + 12);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(file[4..8], 48u32.to_le_bytes());
        assert_eq!(&file[8..16], b"WAVEfmt ");
        // Plain samples, one channel, 16 kHz, 32 000 bytes a second.
        assert_eq!(file[20..24], [1, 0, 1, 0]);
        assert_eq!(file[24..28], 16_000u32.to_le_bytes());
        assert_eq!(file[28..32], 32_000u32.to_le_bytes());
        // Two bytes a sample, of 16 bits.
        assert_eq!(file[32..36], [2, 0, 16, 0]);
        assert_eq!(&file[36..40], b"data");
        assert_eq!(file[40..44], 12u32.to_le_bytes());
        let samples: Vec<i16> = file[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|bytes| i16::from_le_bytes(*bytes))
            .collect();
        // What is too loud is cut, not wrapped around.
        assert_eq!(samples, [0, 16_384, -16_384, 32_767, -32_767, 32_767]);
    }

    #[test]
    fn no_speech_gives_an_empty_file_that_is_still_a_file() {
        let file = encode(&[], 16_000);
        assert_eq!(file.len(), 44);
        assert_eq!(file[40..44], [0; 4]);
    }
}
