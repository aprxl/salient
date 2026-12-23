//! A decoded or generated piece of sound held in memory, as 16-bit samples at
//! its own rate. The mixer resamples as it plays.

use rodio::{Decoder, Source};
use std::io::Cursor;

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub rate: u32,
    /// 1 or 2.
    pub channels: usize,
    /// Interleaved.
    pub data: Vec<i16>,
}

/// Working form while processing: interleaved floats.
#[derive(Clone, Debug)]
pub struct Wave {
    pub rate: u32,
    pub channels: usize,
    pub data: Vec<f32>,
}

impl Wave {
    pub fn mono(rate: u32, data: Vec<f32>) -> Self {
        Self {
            rate,
            channels: 1,
            data,
        }
    }

    pub fn frames(&self) -> usize {
        self.data.len() / self.channels
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate as f32
    }

    pub fn peak(&self) -> f32 {
        self.data.iter().fold(0., |p, s| p.max(s.abs()))
    }

    pub fn scale(&mut self, by: f32) {
        self.data.iter_mut().for_each(|s| *s *= by);
    }

    /// The loudest channel of one frame.
    pub fn level(&self, frame: usize) -> f32 {
        let at = frame * self.channels;
        self.data[at..at + self.channels]
            .iter()
            .fold(0., |p, s| p.max(s.abs()))
    }

    /// Frames `from..to`, clamped to what there is.
    pub fn slice(&self, from: usize, to: usize) -> Wave {
        let to = to.min(self.frames());
        let from = from.min(to);
        Wave {
            rate: self.rate,
            channels: self.channels,
            data: self.data[from * self.channels..to * self.channels].to_vec(),
        }
    }

    /// Ramp the first `head` and last `tail` seconds from and to nothing.
    pub fn fade(&mut self, head: f32, tail: f32) {
        let frames = self.frames();
        let head = ((head * self.rate as f32) as usize).min(frames);
        let tail = ((tail * self.rate as f32) as usize).min(frames);
        let channels = self.channels;
        for i in 0..head {
            let g = i as f32 / head as f32;
            for s in &mut self.data[i * channels..(i + 1) * channels] {
                *s *= g;
            }
        }
        for i in 0..tail {
            let g = i as f32 / tail as f32;
            let at = frames - 1 - i;
            for s in &mut self.data[at * channels..(at + 1) * channels] {
                *s *= g;
            }
        }
    }

    pub fn into_clip(self) -> Clip {
        Clip {
            rate: self.rate,
            channels: self.channels,
            data: self
                .data
                .iter()
                .map(|s| (s.clamp(-1., 1.) * 32767.) as i16)
                .collect(),
        }
    }
}

impl Clip {
    pub fn frames(&self) -> usize {
        self.data.len() / self.channels
    }

    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate as f32
    }

    pub fn wave(&self) -> Wave {
        Wave {
            rate: self.rate,
            channels: self.channels,
            data: self.data.iter().map(|&s| f32::from(s) / 32767.).collect(),
        }
    }
}

/// Decode an OGG Vorbis or MP3 file, at most `limit` seconds of it. More than
/// two channels are cut to the first two.
pub fn decode(bytes: &'static [u8], limit: f32) -> Result<Wave, String> {
    let decoder = Decoder::builder()
        .with_data(Cursor::new(bytes))
        .with_byte_len(bytes.len() as u64)
        .build()
        .map_err(|e| e.to_string())?;
    let rate = decoder.sample_rate().get();
    let source = usize::from(decoder.channels().get());
    let channels = source.min(2);
    let most = (f64::from(limit) * f64::from(rate)) as usize * source;
    let mut data = Vec::new();
    for (i, sample) in decoder.take(most).enumerate() {
        if i % source < channels {
            data.push(sample);
        }
    }
    data.truncate(data.len() / channels * channels);
    if data.is_empty() {
        return Err("no sound in the file".to_string());
    }
    Ok(Wave {
        rate,
        channels,
        data,
    })
}
