//! The mixer itself: ambient loops and one-shot voices into one stereo stream.
//! It runs on the audio thread, or without any device into a file.

use super::{
    Volumes,
    bank::{Bank, Id},
    mix::{LAYERS, Layer},
};
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, sync_channel},
};

pub const RATE: u32 = 48_000;
/// One-shots heard at once.
pub const MAX_VOICES: usize = 8;
/// Frames worked at a time.
const BLOCK: usize = 256;
/// Seconds to cut a voice or everything without a click.
const CUT: f32 = 0.02;
/// Seconds to fade out when the window loses focus, and back.
const FOCUS: f32 = 0.4;
/// Above this the output is pressed down, never reaching full scale.
const KNEE: f32 = 0.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Ambience,
    /// Events and the interface.
    Events,
    Alarms,
}

/// A sound to be played once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    pub id: Id,
    pub bus: Bus,
    pub gain: f32,
    /// -1 left to 1 right.
    pub pan: f32,
    /// Low-pass corner in hertz for distance, or 0 for none.
    pub muffle: f32,
    /// Seconds before it starts.
    pub delay: f32,
    /// Higher takes a voice from lower.
    pub priority: u8,
    /// Heard even through the silence a MIRV brings.
    pub through_silence: bool,
}

/// How things stand, sent every frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub layers: [f32; LAYERS],
    pub volumes: Volumes,
    pub focused: bool,
    /// A MIRV is in the air: nothing but its own sounds.
    pub silence: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    Frame(Frame),
    Play(Shot),
    /// Stop every voice now.
    Cut,
}

/// Messages that may wait when nothing is listening; more are dropped.
const QUEUE: usize = 256;

pub fn channel() -> (SyncSender<Message>, Receiver<Message>) {
    sync_channel(QUEUE)
}

struct Voice {
    shot: Shot,
    /// Position in the clip, in its own frames.
    at: f64,
    /// Frames of output still to wait.
    wait: usize,
    /// Falls to nothing once the voice is cut.
    fade: f32,
    cut: bool,
    filter: [[f32; 2]; 2],
    age: u64,
}

pub struct Mixer {
    bank: Arc<Bank>,
    messages: Receiver<Message>,
    frame: Frame,
    /// Each ambient loop's place and present gain.
    loops: [(f64, f32); LAYERS],
    voices: Vec<Voice>,
    /// Gains of the three buses and of the window's focus, as they move.
    buses: [f32; 3],
    focus: f32,
    started: u64,
}

/// Move `from` towards `to` by at most `step`.
fn approach(from: f32, to: f32, step: f32) -> f32 {
    from + (to - from).clamp(-step, step)
}

fn press(x: f32) -> f32 {
    let size = x.abs();
    if size <= KNEE {
        return x;
    }
    let room = 0.98 - KNEE;
    x.signum() * (KNEE + room * ((size - KNEE) / room).tanh())
}

impl Mixer {
    pub fn new(bank: Arc<Bank>, messages: Receiver<Message>) -> Self {
        Self {
            bank,
            messages,
            frame: Frame {
                focused: true,
                ..Frame::default()
            },
            loops: [(0., 0.); LAYERS],
            voices: Vec::new(),
            buses: [0.; 3],
            focus: 1.,
            started: 0,
        }
    }

    /// Voices sounding or waiting to.
    pub fn voices(&self) -> usize {
        self.voices.iter().filter(|v| !v.cut).count()
    }

    /// Take in what has been sent. Without a device this empties the queue so
    /// that old sounds are not all played when one appears.
    pub fn discard(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            if let Message::Frame(frame) = message {
                self.frame = frame;
            }
        }
        self.voices.clear();
    }

    fn receive(&mut self) {
        while let Ok(message) = self.messages.try_recv() {
            match message {
                Message::Frame(frame) => self.frame = frame,
                Message::Play(shot) => self.start(shot),
                Message::Cut => self.voices.iter_mut().for_each(|v| v.cut = true),
            }
        }
    }

    fn start(&mut self, shot: Shot) {
        if self.frame.silence && !shot.through_silence {
            return;
        }
        if self.voices() >= MAX_VOICES {
            // The least important, and of those the oldest, gives way.
            let weakest = self
                .voices
                .iter_mut()
                .filter(|v| !v.cut)
                .min_by_key(|v| (v.shot.priority, v.age));
            match weakest {
                Some(v) if v.shot.priority <= shot.priority => v.cut = true,
                _ => return,
            }
        }
        self.started += 1;
        self.voices.push(Voice {
            shot,
            at: 0.,
            wait: (shot.delay.max(0.) * RATE as f32) as usize,
            fade: 1.,
            cut: false,
            filter: [[0.; 2]; 2],
            age: self.started,
        });
    }

    /// Fill `out`, interleaved stereo at [`RATE`].
    pub fn render(&mut self, out: &mut [f32]) {
        for block in out.chunks_mut(BLOCK * 2) {
            self.receive();
            self.block(block);
        }
    }

    fn block(&mut self, out: &mut [f32]) {
        out.fill(0.);
        let frames = out.len() / 2;
        let seconds = frames as f32 / RATE as f32;
        let volumes = self.frame.volumes;
        let was = self.buses;
        let wanted = [
            volumes.gain(Bus::Ambience),
            volumes.gain(Bus::Events),
            volumes.gain(Bus::Alarms),
        ];
        for (bus, to) in self.buses.iter_mut().zip(wanted) {
            *bus = approach(*bus, to, seconds / 0.05);
        }
        for &layer in Layer::ALL {
            let i = layer as usize;
            let (at, gain) = &mut self.loops[i];
            let silent = self.frame.silence;
            let to = if silent { 0. } else { self.frame.layers[i] };
            let next = approach(*gain, to, seconds / if silent { CUT } else { 0.1 });
            let (from, till) = (*gain * was[0], next * self.buses[0]);
            *gain = next;
            let Some(clip) = self.bank.get(layer.clip()) else {
                continue;
            };
            if from == 0. && till == 0. {
                continue;
            }
            let length = clip.frames();
            let step = f64::from(clip.rate) / f64::from(RATE);
            let right = clip.channels - 1;
            for f in 0..frames {
                let g = (from + (till - from) * f as f32 / frames as f32) / 32767.;
                let n = *at as usize % length;
                let m = (n + 1) % length;
                let t = at.fract() as f32;
                let read = |c: usize| {
                    let a = f32::from(clip.data[n * clip.channels + c]);
                    let b = f32::from(clip.data[m * clip.channels + c]);
                    a + (b - a) * t
                };
                out[f * 2] += read(0) * g;
                out[f * 2 + 1] += read(right) * g;
                *at = (*at + step) % length as f64;
            }
        }
        let bank = &self.bank;
        let buses = self.buses;
        self.voices.retain_mut(|v| {
            let Some(clip) = bank.get(v.shot.id) else {
                // Not decoded yet: better silent than late.
                return false;
            };
            let bus = v.shot.bus as usize;
            let step = f64::from(clip.rate) / f64::from(RATE);
            let angle = (v.shot.pan.clamp(-0.8, 0.8) + 1.) * std::f32::consts::FRAC_PI_4;
            let pan = [angle.cos(), angle.sin()].map(|g| g * std::f32::consts::SQRT_2);
            let smooth = if v.shot.muffle > 0. {
                1. - (-std::f32::consts::TAU * v.shot.muffle / RATE as f32).exp()
            } else {
                1.
            };
            let right = clip.channels - 1;
            for f in 0..frames {
                if v.wait > 0 {
                    if v.cut {
                        return false;
                    }
                    v.wait -= 1;
                    continue;
                }
                let n = v.at as usize;
                if n + 1 >= clip.frames() {
                    return false;
                }
                if v.cut {
                    v.fade -= 1. / (CUT * RATE as f32);
                    if v.fade <= 0. {
                        return false;
                    }
                }
                let t = v.at.fract() as f32;
                let level = was[bus] + (buses[bus] - was[bus]) * f as f32 / frames as f32;
                let g = v.shot.gain * v.fade * level / 32767.;
                for (side, c) in [0, right].into_iter().enumerate() {
                    let a = f32::from(clip.data[n * clip.channels + c]);
                    let b = f32::from(clip.data[(n + 1) * clip.channels + c]);
                    let mut x = (a + (b - a) * t) * g * pan[side];
                    if smooth < 1. {
                        for pole in &mut v.filter {
                            pole[side] += (x - pole[side]) * smooth;
                            x = pole[side];
                        }
                    }
                    out[f * 2 + side] += x;
                }
                v.at += step;
            }
            true
        });
        let from = self.focus;
        let to = if self.frame.focused { 1. } else { 0. };
        self.focus = approach(from, to, seconds / FOCUS);
        for (f, pair) in out.chunks_mut(2).enumerate() {
            let focus = from + (self.focus - from) * f as f32 / frames as f32;
            pair.iter_mut().for_each(|s| *s = press(*s * focus));
        }
    }
}
