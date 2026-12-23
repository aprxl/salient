//! Measurements of a piece of sound, standing in for ears: level, loudness,
//! silence, onsets, tone and how well a loop closes.

use super::clip::Wave;

/// Level in decibels below full scale.
pub fn db(x: f32) -> f32 {
    20. * x.max(1e-6).log10()
}

pub fn from_db(db: f32) -> f32 {
    10f32.powf(db / 20.)
}

/// A second-order filter.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

impl Biquad {
    fn new(b: [f32; 3], a0: f32, a: [f32; 2]) -> Self {
        Self {
            b: b.map(|v| v / a0),
            a: a.map(|v| v / a0),
            z: [0.; 2],
        }
    }

    fn parts(rate: f32, hz: f32, q: f32) -> (f32, f32) {
        let w = std::f32::consts::TAU * (hz / rate).min(0.45);
        (w.cos(), w.sin() / (2. * q))
    }

    pub fn low_pass(rate: f32, hz: f32, q: f32) -> Self {
        let (c, al) = Self::parts(rate, hz, q);
        let b = (1. - c) * 0.5;
        Self::new([b, 1. - c, b], 1. + al, [-2. * c, 1. - al])
    }

    pub fn high_pass(rate: f32, hz: f32, q: f32) -> Self {
        let (c, al) = Self::parts(rate, hz, q);
        let b = (1. + c) * 0.5;
        Self::new([b, -(1. + c), b], 1. + al, [-2. * c, 1. - al])
    }

    pub fn band_pass(rate: f32, hz: f32, q: f32) -> Self {
        let (c, al) = Self::parts(rate, hz, q);
        Self::new([al, 0., -al], 1. + al, [-2. * c, 1. - al])
    }

    /// Raise everything above `hz` by `gain` decibels.
    pub fn high_shelf(rate: f32, hz: f32, gain: f32) -> Self {
        let a = 10f32.powf(gain / 40.);
        let (c, al) = Self::parts(rate, hz, std::f32::consts::FRAC_1_SQRT_2);
        let k = 2. * a.sqrt() * al;
        Self::new(
            [
                a * ((a + 1.) + (a - 1.) * c + k),
                -2. * a * ((a - 1.) + (a + 1.) * c),
                a * ((a + 1.) + (a - 1.) * c - k),
            ],
            (a + 1.) - (a - 1.) * c + k,
            [2. * ((a - 1.) - (a + 1.) * c), (a + 1.) - (a - 1.) * c - k],
        )
    }

    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// Mean square of every `window` seconds (stepping by half), after `filters`.
fn blocks(w: &Wave, window: f32, filters: &[Biquad]) -> Vec<f32> {
    let size = ((window * w.rate as f32) as usize).clamp(1, w.frames().max(1));
    let step = (size / 2).max(1);
    let mut power = vec![0f32; w.frames()];
    for channel in 0..w.channels {
        let mut filters = filters.to_vec();
        for (i, p) in power.iter_mut().enumerate() {
            let mut x = w.data[i * w.channels + channel];
            for f in &mut filters {
                x = f.run(x);
            }
            *p += x * x / w.channels as f32;
        }
    }
    let mut out = Vec::new();
    let mut at = 0;
    while at + size <= power.len() {
        out.push(power[at..at + size].iter().sum::<f32>() / size as f32);
        at += step;
    }
    out
}

/// Loudness in decibels, weighted as the ear hears and ignoring the quiet
/// between sounds, roughly as LUFS does. Short sounds count over 100 ms.
pub fn loudness(w: &Wave) -> f32 {
    let rate = w.rate as f32;
    let weighting = [
        Biquad::high_shelf(rate, 1500., 4.),
        Biquad::high_pass(rate, 60., 0.5),
    ];
    let blocks = blocks(w, 0.1, &weighting);
    let loudest = blocks.iter().copied().fold(0., f32::max);
    // Within 20 dB of the loudest block.
    let (mut sum, mut n) = (0., 0);
    for &b in &blocks {
        if b >= loudest * 0.01 {
            sum += b;
            n += 1;
        }
    }
    10. * (sum / n.max(1) as f32).max(1e-12).log10()
}

/// Share of the energy below 250 Hz, up to 2 kHz, up to 6 kHz and above.
pub fn spectrum(w: &Wave) -> [f32; 4] {
    let rate = w.rate as f32;
    let q = std::f32::consts::FRAC_1_SQRT_2;
    let low = |hz| Biquad::low_pass(rate, hz, q);
    let high = |hz| Biquad::high_pass(rate, hz, q);
    let bands: [&[Biquad]; 4] = [
        &[low(250.), low(250.)],
        &[high(250.), high(250.), low(2000.), low(2000.)],
        &[high(2000.), high(2000.), low(6000.), low(6000.)],
        &[high(6000.), high(6000.)],
    ];
    let energy = bands.map(|f| blocks(w, 0.1, f).iter().sum::<f32>());
    let total: f32 = energy.iter().sum::<f32>().max(1e-12);
    energy.map(|e| e / total)
}

/// Seconds at the start and end that stay under `floor` decibels.
pub fn silence(w: &Wave, floor: f32) -> [f32; 2] {
    let floor = from_db(floor);
    let n = w.frames();
    let lead = (0..n).find(|&i| w.level(i) > floor).unwrap_or(n);
    let tail = (0..n)
        .rev()
        .find(|&i| w.level(i) > floor)
        .map_or(n, |i| n - 1 - i);
    [lead, tail].map(|f| f as f32 / w.rate as f32)
}

/// Times at which the level jumps up by 9 dB within 10 ms, at least `apart`
/// seconds from the one before.
pub fn onsets(w: &Wave, apart: f32) -> Vec<f32> {
    let size = (w.rate as usize / 100).max(1);
    let levels: Vec<f32> = (0..w.frames() / size)
        .map(|b| {
            let range = b * size..(b + 1) * size;
            range.map(|i| w.level(i)).fold(0., f32::max)
        })
        .collect();
    let top = levels.iter().copied().fold(0., f32::max);
    let mut found: Vec<f32> = Vec::new();
    let mut floor = 0f32;
    for (i, &l) in levels.iter().enumerate() {
        let at = (i * size) as f32 / w.rate as f32;
        if l > floor * 2.8 && l > top * 0.12 && found.last().is_none_or(|t| at - t >= apart) {
            found.push(at);
        }
        floor = l.max(floor * 0.7);
    }
    found
}

/// The largest step from one sample to the next, on any channel.
pub fn largest_step(w: &Wave) -> f32 {
    w.data
        .iter()
        .zip(w.data.iter().skip(w.channels))
        .fold(0., |m, (a, b)| m.max((b - a).abs()))
}

/// How a loop closes: the step across the seam against the largest step
/// inside, and how far the level just before differs from just after, in dB.
pub fn seam(w: &Wave) -> [f32; 2] {
    let n = w.frames();
    if n < 2 {
        return [0.; 2];
    }
    let jump = (0..w.channels)
        .map(|c| (w.data[c] - w.data[(n - 1) * w.channels + c]).abs())
        .fold(0., f32::max);
    let part = (w.rate as usize / 4).min(n / 2);
    let rms = |from: usize| {
        let s = &w.data[from * w.channels..(from + part) * w.channels];
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    };
    [
        jump / largest_step(w).max(1e-6),
        db(rms(n - part)) - db(rms(0)),
    ]
}

#[derive(Clone, Debug)]
pub struct Report {
    pub seconds: f32,
    pub channels: usize,
    pub rate: u32,
    pub peak_db: f32,
    pub loudness_db: f32,
    pub dc: f32,
    /// Silence at the start and end, below -50 dB.
    pub silence: [f32; 2],
    pub onsets: Vec<f32>,
    pub spectrum: [f32; 4],
    /// Level over the first 2 ms, against the peak: near 0 dB starts abruptly.
    pub start_db: f32,
}

pub fn report(w: &Wave) -> Report {
    let head = (w.rate as usize / 500).min(w.frames());
    let start = (0..head).map(|i| w.level(i)).fold(0., f32::max);
    Report {
        seconds: w.seconds(),
        channels: w.channels,
        rate: w.rate,
        peak_db: db(w.peak()),
        loudness_db: loudness(w),
        dc: w.data.iter().sum::<f32>() / w.data.len().max(1) as f32,
        silence: silence(w, -50.),
        onsets: onsets(w, 0.05),
        spectrum: spectrum(w),
        start_db: db(start) - db(w.peak()),
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let onsets: Vec<String> = self
            .onsets
            .iter()
            .take(8)
            .map(|t| format!("{t:.2}"))
            .collect();
        write!(
            f,
            "{:7.2}s {}ch {:5} pk {:6.1} loud {:6.1} dc {:+.4} sil {:.2}/{:.2} start {:6.1} \
             band {:2.0}/{:2.0}/{:2.0}/{:2.0} on {} [{}]",
            self.seconds,
            self.channels,
            self.rate,
            self.peak_db,
            self.loudness_db,
            self.dc,
            self.silence[0],
            self.silence[1],
            self.start_db,
            self.spectrum[0] * 100.,
            self.spectrum[1] * 100.,
            self.spectrum[2] * 100.,
            self.spectrum[3] * 100.,
            self.onsets.len(),
            onsets.join(" "),
        )
    }
}
