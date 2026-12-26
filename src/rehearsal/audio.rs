use super::{Feed, SAMPLES};
use screencapturekit::cm::CMSampleBuffer;
use std::io;

pub type Mix = [[f32; 2]; SAMPLES];

pub(super) struct Packet {
    pub(super) start: i64,
    pub(super) samples: Vec<[f32; 2]>,
}

fn decode(sample: &CMSampleBuffer, epoch: f64) -> io::Result<Packet> {
    let invalid = || {
        io::Error::other("音声形式を読み取れません。モノラルまたはステレオのPCMを使用してください")
    };
    let f = sample.format_description().ok_or_else(invalid)?;
    let rate = f.audio_sample_rate().ok_or_else(invalid)?;
    let channels = f.audio_channel_count().ok_or_else(invalid)? as usize;
    let float = f.audio_is_float();
    let bits = f.audio_bits_per_channel().ok_or_else(invalid)?;
    if f.media_subtype_raw() != u32::from_be_bytes(*b"lpcm")
        || !(1..=2).contains(&channels)
        || !(8000.0..=192000.0).contains(&rate)
        || f.audio_is_big_endian()
        || !matches!((float, bits), (true, 32) | (false, 16))
    {
        return Err(invalid());
    }
    let pts = sample
        .presentation_timestamp()
        .as_seconds()
        .ok_or_else(invalid)?;
    let list = sample.audio_buffer_list().map_err(|_| invalid())?;
    let left = list.get(0).ok_or_else(invalid)?.data();
    let right = list.get(1).map(|b| b.data());
    let frames = usize::try_from(sample.num_samples()).map_err(|_| invalid())?;
    let bytes = (bits / 8) as usize;
    let step = if right.is_some() { 1 } else { channels };
    if frames == 0
        || frames > rate as usize
        || left.len() < frames * step * bytes
        || right.is_some_and(|b| b.len() < frames * bytes)
    {
        return Err(invalid());
    }
    let read = |i: usize, c: usize| {
        let (data, index) = match (right, c) {
            (Some(r), 1) => (r, i),
            _ => (left, i * step + c.min(step - 1)),
        };
        let pos = index * bytes;
        let value = if float {
            f32::from_le_bytes(data[pos..pos + 4].try_into().unwrap())
        } else {
            i16::from_le_bytes(data[pos..pos + 2].try_into().unwrap()) as f32 / 32768.
        };
        if value.is_finite() { value } else { 0. }
    };
    let start = ((pts - epoch) * 48000.).round() as i64;
    let count = ((frames as f64) * 48000. / rate).round() as usize;
    let samples = (0..count)
        .map(|k| {
            let x = k as f64 * rate / 48000.;
            let i = (x as usize).min(frames - 1);
            std::array::from_fn(|c| {
                read(i, c) + (read((i + 1).min(frames - 1), c) - read(i, c)) * x.fract() as f32
            })
        })
        .collect();
    Ok(Packet { start, samples })
}

impl Packet {
    pub(super) fn mix(&self, first: i64, gain: f32, mix: &mut Mix) {
        let offset = self.start - first;
        let src = (-offset).max(0) as usize;
        let dst = offset.max(0) as usize;
        for (out, input) in mix.iter_mut().skip(dst).zip(self.samples.iter().skip(src)) {
            out[0] += input[0] * gain;
            out[1] += input[1] * gain;
        }
    }
}

pub struct Track {
    feed: Feed,
    gain: f32,
    pending: Option<Packet>,
    pub received: bool,
}
impl Track {
    pub fn new(feed: Feed, gain: u8) -> Self {
        Self {
            feed,
            gain: gain as f32 / 100.,
            pending: None,
            received: false,
        }
    }
    pub fn render(&mut self, epoch: f64, first: i64, mix: &mut Mix) -> io::Result<()> {
        let end = first + SAMPLES as i64;
        loop {
            let packet = if let Some(packet) = self.pending.take() {
                packet
            } else if let Some(sample) = self.feed.pop() {
                decode(&sample, epoch)?
            } else {
                break;
            };
            if packet.start >= end {
                self.pending = Some(packet);
                break;
            }
            let stop = packet.start + packet.samples.len() as i64;
            if stop > first {
                self.received = true;
                packet.mix(first, self.gain, mix);
            }
            if stop > end {
                self.pending = Some(packet);
                break;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn align_and_mix_across_frame_boundary() {
        let mut mix = [[0.; 2]; SAMPLES];
        let a = Packet {
            start: -1,
            samples: vec![[0., 0.], [1., -1.], [0.5, 0.5]],
        };
        a.mix(0, 0.5, &mut mix);
        let b = Packet {
            start: 1,
            samples: vec![[1., 0.]; SAMPLES],
        };
        b.mix(0, 0.25, &mut mix);
        assert_eq!(mix[0], [0.5, -0.5]);
        assert_eq!(mix[1], [0.5, 0.25]);
        let mut next = [[0.; 2]; SAMPLES];
        b.mix(SAMPLES as i64, 0.25, &mut next);
        assert_eq!(next[0], [0.25, 0.]);
        assert_eq!(next[1], [0., 0.]);
    }
}
