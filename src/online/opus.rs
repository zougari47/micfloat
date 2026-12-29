//! Speech as an Ogg Opus file: about a tenth of the WAV file, so that it is
//! up at the service much sooner on a slow line. Opus is made for speech and
//! loses nothing that a service needs to know the words.

use std::ptr;

use ogg::{PacketWriteEndInfo, PacketWriter};
use unsafe_libopus::{
    opus_encode_float, opus_encoder_create, opus_encoder_ctl, opus_encoder_destroy, OpusEncoder,
    OPUS_APPLICATION_VOIP, OPUS_GET_LOOKAHEAD_REQUEST, OPUS_OK, OPUS_SET_BITRATE_REQUEST,
    OPUS_SET_SIGNAL_REQUEST, OPUS_SIGNAL_VOICE,
};

/// Bits for each second of speech. Opus says that speech of this width is
/// clear from about 20 000 on.
const BITRATE: i32 = 32_000;

/// The seconds of speech in one packet.
const FRAME: f32 = 0.02;

/// Ogg counts the samples of Opus as if there were this many each second,
/// whatever the rate of the speech is.
const OGG_RATE: u64 = 48_000;

/// No packet of one frame is larger, says Opus.
const LARGEST_PACKET: usize = 4000;

/// The number of the one stream in the file. Any number does.
const STREAM: u32 = 0x6d69_6366;

/// A whole Ogg Opus file with these samples, one channel.
pub fn encode(samples: &[f32], sample_rate: u32) -> Result<Vec<u8>, String> {
    let encoder = Encoder::new(sample_rate)?;
    let frame = (sample_rate as f32 * FRAME) as usize;
    let in_ogg = |count: usize| count as u64 * OGG_RATE / sample_rate as u64;
    // The encoder is this far behind. A player drops as much at the start,
    // and the end needs as much silence to come out whole.
    let behind = encoder.behind()?;
    let skipped = in_ogg(behind);
    let last = skipped + in_ogg(samples.len());

    let mut file = PacketWriter::new(Vec::new());
    let mut write = |packet: Vec<u8>, end, position| {
        file.write_packet(packet, STREAM, end, position)
            .map_err(|error| format!("the Ogg file took no packet: {error}"))
    };
    write(head(sample_rate, skipped as u16), PacketWriteEndInfo::EndPage, 0)?;
    write(tags(), PacketWriteEndInfo::EndPage, 0)?;

    let frames = (samples.len() + behind).div_ceil(frame).max(1);
    let mut padded = vec![0.0; frame];
    for index in 0..frames {
        let from = (index * frame).min(samples.len());
        let rest = &samples[from..];
        let speech = if rest.len() >= frame {
            &rest[..frame]
        } else {
            padded[..rest.len()].copy_from_slice(rest);
            padded[rest.len()..].fill(0.0);
            &padded[..]
        };
        let packet = encoder.packet(speech)?;
        let (end, position) = if index + 1 == frames {
            // Less than the frames hold: the silence at the end is not speech.
            (PacketWriteEndInfo::EndStream, last)
        } else {
            let so_far = in_ogg((index + 1) * frame);
            (PacketWriteEndInfo::NormalPacket, so_far.min(last))
        };
        write(packet, end, position)?;
    }
    Ok(file.into_inner())
}

/// The first packet: what the stream is.
fn head(sample_rate: u32, skipped: u16) -> Vec<u8> {
    let mut head = b"OpusHead".to_vec();
    // Version 1, one channel.
    head.extend([1, 1]);
    head.extend(skipped.to_le_bytes());
    head.extend(sample_rate.to_le_bytes());
    // No change of the loudness, and the plain order of channels.
    head.extend([0, 0, 0]);
    head
}

/// The second packet: who made the file, and no comments.
fn tags() -> Vec<u8> {
    let maker = b"micfloat";
    let mut tags = b"OpusTags".to_vec();
    tags.extend((maker.len() as u32).to_le_bytes());
    tags.extend(maker);
    tags.extend(0u32.to_le_bytes());
    tags
}

/// The encoder of the Opus library, which is C turned into Rust and so wants
/// pointers.
struct Encoder(*mut OpusEncoder);

impl Encoder {
    fn new(sample_rate: u32) -> Result<Self, String> {
        let mut error = OPUS_OK;
        // SAFETY: `error` lives through the call, and the library checks the
        // rate and the channels itself.
        let encoder = unsafe {
            opus_encoder_create(sample_rate as i32, 1, OPUS_APPLICATION_VOIP, &mut error)
        };
        if encoder.is_null() || error != OPUS_OK {
            return Err(format!("Opus made no encoder: error {error}"));
        }
        let encoder = Self(encoder);
        encoder.set(OPUS_SET_BITRATE_REQUEST, BITRATE)?;
        encoder.set(OPUS_SET_SIGNAL_REQUEST, OPUS_SIGNAL_VOICE)?;
        Ok(encoder)
    }

    fn set(&self, what: i32, value: i32) -> Result<(), String> {
        // SAFETY: the encoder is alive until `drop`.
        match unsafe { opus_encoder_ctl!(self.0, what, value) } {
            OPUS_OK => Ok(()),
            error => Err(format!("Opus took no setting {what}: error {error}")),
        }
    }

    /// The samples that the encoder is behind its input.
    fn behind(&self) -> Result<usize, String> {
        let mut samples = 0;
        // SAFETY: the encoder is alive until `drop`.
        match unsafe { opus_encoder_ctl!(self.0, OPUS_GET_LOOKAHEAD_REQUEST, &mut samples) } {
            OPUS_OK => Ok(samples as usize),
            error => Err(format!("Opus did not say how far it is behind: error {error}")),
        }
    }

    /// One frame of speech as a packet.
    fn packet(&self, frame: &[f32]) -> Result<Vec<u8>, String> {
        let mut packet = vec![0; LARGEST_PACKET];
        // SAFETY: the encoder is alive, it reads `frame.len()` samples of one
        // channel and writes no more than the length of `packet`.
        let size = unsafe {
            opus_encode_float(
                self.0,
                frame.as_ptr(),
                frame.len() as i32,
                packet.as_mut_ptr(),
                packet.len() as i32,
            )
        };
        if size < 0 {
            return Err(format!("Opus made no packet: error {size}"));
        }
        packet.truncate(size as usize);
        Ok(packet)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: made by `opus_encoder_create`, and freed only here.
        unsafe { opus_encoder_destroy(self.0) };
        self.0 = ptr::null_mut();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ogg::PacketReader;
    use std::io::Cursor;

    const RATE: u32 = 16_000;

    /// A tone that rises and falls, which is harder to pack than silence.
    fn sound(seconds: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize)
            .map(|index| {
                let time = index as f32 / RATE as f32;
                0.3 * (time * 2.0 * std::f32::consts::PI * (200.0 + 150.0 * (time * 3.0).sin()))
                    .sin()
            })
            .collect()
    }

    /// The packets of a file, each with the place that its page ends at.
    fn packets(file: &[u8]) -> Vec<(Vec<u8>, u64, bool)> {
        let mut reader = PacketReader::new(Cursor::new(file));
        let mut packets = Vec::new();
        while let Some(packet) = reader.read_packet().unwrap() {
            let (place, last) = (packet.absgp_page(), packet.last_in_stream());
            packets.push((packet.data, place, last));
        }
        packets
    }

    #[test]
    fn the_file_says_what_it_is() {
        let file = encode(&sound(1.0), RATE).unwrap();
        assert_eq!(&file[..4], b"OggS");
        let packets = packets(&file);
        let head = &packets[0].0;
        assert_eq!(head.len(), 19);
        assert_eq!(&head[..8], b"OpusHead");
        assert_eq!(head[8..10], [1, 1]);
        assert_eq!(head[12..16], RATE.to_le_bytes());
        assert_eq!(&packets[1].0[..8], b"OpusTags");
        // A second of speech in frames of 20 ms, and one more for the end.
        assert_eq!(packets.len(), 2 + 51);
        assert!(packets.last().unwrap().2);
    }

    #[test]
    fn the_file_is_as_long_as_the_speech() {
        for samples in [0, 1, 319, 320, 16_000, 16_001, 100_000] {
            let file = encode(&vec![0.1; samples], RATE).unwrap();
            let packets = packets(&file);
            let skipped = u16::from_le_bytes([packets[0].0[10], packets[0].0[11]]) as u64;
            let end = packets.last().unwrap().1;
            assert_eq!(end - skipped, samples as u64 * 3, "{samples} samples");
        }
    }

    #[test]
    fn it_is_far_smaller_than_the_wav_file() {
        let speech = sound(10.0);
        let file = encode(&speech, RATE).unwrap();
        let wav = speech.len() * 2;
        assert!(file.len() * 6 < wav, "{} of {wav} bytes", file.len());
    }

    #[test]
    fn a_rate_that_opus_does_not_know_is_an_error() {
        assert!(encode(&[0.0; 100], 44_100).is_err());
    }
}
