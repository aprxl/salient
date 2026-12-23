//! Sounds made in code: what no recording was wanted for. All are mono at the
//! mixer's rate and repeatable from their seeds.

use super::{analysis::Biquad, clip::Wave, mixer::RATE};
use std::f32::consts::{FRAC_1_SQRT_2, TAU};

const R: f32 = RATE as f32;

struct Noise(u32);

impl Noise {
    /// Uniform in -1 to 1.
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2. - 1.
    }

    /// Uniform in 0 to 1.
    fn share(&mut self) -> f32 {
        self.next() * 0.5 + 0.5
    }
}

fn samples(seconds: f32) -> usize {
    (seconds * R) as usize
}

/// A slow wander between 0 and 1, changing target every `every` seconds.
fn wander(n: usize, every: f32, noise: &mut Noise) -> Vec<f32> {
    let step = samples(every).max(1);
    let (mut from, mut to) = (noise.share(), noise.share());
    (0..n)
        .map(|i| {
            if i % step == 0 && i > 0 {
                (from, to) = (to, noise.share());
            }
            let t = (i % step) as f32 / step as f32;
            from + (to - from) * t * t * (3. - 2. * t)
        })
        .collect()
}

/// A hand-cranked air raid siren: the pitch follows the arm on the crank,
/// which winds up, eases, winds up again and lets go.
pub fn siren() -> Wave {
    // Seconds and crank speed, 0 to 1.
    const CRANK: [(f32, f32); 7] = [
        (0.0, 0.05),
        (1.6, 1.0),
        (2.6, 0.93),
        (3.3, 0.62),
        (4.4, 1.0),
        (5.2, 0.9),
        (7.4, 0.12),
    ];
    let n = samples(CRANK[CRANK.len() - 1].0);
    let mut noise = Noise(0x51_4E);
    let mut out = Vec::with_capacity(n);
    let mut phase = [0f32; 2];
    let mut lag = CRANK[0].1;
    let mut tone = Biquad::low_pass(R, 2400., FRAC_1_SQRT_2);
    for i in 0..n {
        let t = i as f32 / R;
        let k = CRANK
            .iter()
            .position(|c| c.0 > t)
            .unwrap_or(CRANK.len() - 1);
        let (a, b) = (CRANK[k.max(1) - 1], CRANK[k]);
        let wanted = a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0)).clamp(0., 1.);
        // The rotor is heavy.
        lag += (wanted - lag) * (1. / (0.18 * R));
        // The unevenness of a hand on the handle.
        let speed = lag * (1. + 0.012 * (TAU * 2.3 * t).sin());
        let mut x = 0.;
        // Two rotors a minor third apart.
        for (rotor, ratio) in [1., 1.2].into_iter().enumerate() {
            phase[rotor] = (phase[rotor] + 560. * speed * ratio / R).fract();
            let p = TAU * phase[rotor];
            x += p.sin() + 0.45 * (2. * p).sin() + 0.25 * (3. * p).sin() + 0.1 * (5. * p).sin();
        }
        let air = noise.next() * 0.12;
        out.push(tone.run(x + air) * 0.2 * lag.powf(1.3));
    }
    let mut w = Wave::mono(RATE, out);
    w.fade(0.15, 0.8);
    w
}

/// Far-off fire: a low roll with soft irregular thuds.
pub fn rumble(seconds: f32) -> Wave {
    let n = samples(seconds);
    let mut noise = Noise(0xB00);
    let swell = wander(n, 1.3, &mut noise);
    let mut low = [
        Biquad::low_pass(R, 110., FRAC_1_SQRT_2),
        Biquad::low_pass(R, 160., FRAC_1_SQRT_2),
    ];
    let mut body = Biquad::band_pass(R, 190., 0.8);
    let (mut thud, mut wait) = (0f32, samples(0.6));
    let out = (0..n)
        .map(|i| {
            if wait == 0 {
                thud = 0.6 + 1.4 * noise.share();
                wait = samples(0.5 + 2.6 * noise.share());
            }
            wait -= 1;
            thud *= 1. - 1. / (0.35 * R);
            let x = noise.next();
            let first = low[0].run(x);
            let roll = low[1].run(first) * (0.5 + swell[i] * 0.8);
            let knock = body.run(x) * thud * 0.35;
            (roll * (1. + thud) + knock) * 0.6
        })
        .collect();
    Wave::mono(RATE, out)
}

/// Sand creeping over sand.
pub fn hiss(seconds: f32) -> Wave {
    let n = samples(seconds);
    let mut noise = Noise(0x5A4D);
    let gust = wander(n, 1.1, &mut noise);
    let grain = wander(n, 0.07, &mut noise);
    let mut high = Biquad::high_pass(R, 2600., FRAC_1_SQRT_2);
    let mut low = Biquad::low_pass(R, 7500., FRAC_1_SQRT_2);
    let out = (0..n)
        .map(|i| {
            let level = 0.15 + gust[i] * gust[i] * (0.7 + 0.3 * grain[i]);
            low.run(high.run(noise.next())) * level * 0.4
        })
        .collect();
    Wave::mono(RATE, out)
}

/// A Geiger counter on poisoned ground: lone clicks and small flurries.
pub fn geiger(seconds: f32) -> Wave {
    let n = samples(seconds);
    let mut noise = Noise(0x6E16);
    let mut out = vec![0f32; n];
    let mut t = 0.3;
    while t < seconds - 0.3 {
        let at = samples(t);
        let strength = 0.45 + 0.4 * noise.share();
        for i in 0..samples(0.004) {
            let fall = (-(i as f32) / (0.0006 * R)).exp();
            let rise = (i as f32 / 8.).min(1.);
            out[at + i] += noise.next() * fall * rise * strength;
        }
        // Waiting times of random decay, with a flurry now and then.
        let rate = if noise.share() < 0.15 { 14. } else { 2.2 };
        t += (-(noise.share().max(1e-3)).ln() / rate).max(0.02);
    }
    let mut body = Biquad::band_pass(R, 2800., 0.7);
    out.iter_mut().for_each(|s| *s = body.run(*s));
    Wave::mono(RATE, out)
}

/// The one low tone after a MIRV leaves.
pub fn low_tone() -> Wave {
    let n = samples(6.);
    let out = (0..n)
        .map(|i| {
            let t = i as f32 / R;
            let swell = (t / 0.9).min(1.) * ((6. - t) / 2.5).min(1.);
            let beat = 1. + 0.08 * (TAU * 0.7 * t).sin();
            // The upper parts are for speakers that cannot make the root.
            let x = (TAU * 55. * t).sin()
                + 0.55 * (TAU * 110.3 * t).sin()
                + 0.45 * (TAU * 164.6 * t).sin()
                + 0.3 * (TAU * 220.4 * t).sin()
                + 0.14 * (TAU * 329.6 * t).sin();
            x * beat * swell * swell * 0.4
        })
        .collect();
    Wave::mono(RATE, out)
}

/// A warhead coming down far away.
pub fn impact() -> Wave {
    let n = samples(2.6);
    let mut noise = Noise(0x1A9);
    let mut crack = Biquad::low_pass(R, 900., FRAC_1_SQRT_2);
    let mut body = Biquad::low_pass(R, 220., FRAC_1_SQRT_2);
    let mut phase = 0f32;
    let out = (0..n)
        .map(|i| {
            let t = i as f32 / R;
            phase = (phase + (42. + 50. * (-t * 7.).exp()) / R).fract();
            let x = noise.next();
            let thump = (TAU * phase).sin() * (-t / 0.45).exp();
            let burst = crack.run(x) * (-t / 0.12).exp() * 0.7;
            let roll = body.run(x) * (-t / 0.8).exp() * 1.6;
            (thump + burst + roll) * (t / 0.008).min(1.) * 0.4
        })
        .collect();
    let mut w = Wave::mono(RATE, out);
    w.fade(0., 0.5);
    w
}
