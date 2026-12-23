//! A compact record of how the borders moved, for the end-of-match replay.
//!
//! One frame holds the cells that changed during [`FRAME_TICKS`] ticks, each
//! as a single `u32`: waste in the top two bits, owner in the next six, the
//! cell index in the low 24.

use salient_sim::{NationId, Waste};

/// Simulation ticks gathered into one frame.
pub const FRAME_TICKS: u64 = 10;

fn pack(cell: u32, owner: NationId, waste: u8) -> u32 {
    u32::from(waste & 3) << 30 | u32::from(owner & 63) << 24 | (cell & 0x00FF_FFFF)
}

pub struct Recorder {
    /// The map as the match began.
    start: Vec<u32>,
    /// Every change, frame after frame.
    changes: Vec<u32>,
    /// Where each frame ends in `changes`.
    ends: Vec<usize>,
    /// Cells touched since the last frame was closed.
    pending: Vec<u32>,
    touched: Vec<bool>,
    ticks: u64,
}

impl Recorder {
    pub fn new(owner: &[NationId], waste: &[Waste]) -> Self {
        let start = owner
            .iter()
            .zip(waste)
            .enumerate()
            .filter(|(_, (o, w))| **o != 0 || **w != Waste::None)
            .map(|(i, (&o, &w))| pack(i as u32, o, w as u8))
            .collect();
        Self {
            start,
            changes: Vec::new(),
            ends: Vec::new(),
            pending: Vec::new(),
            touched: vec![false; owner.len()],
            ticks: 0,
        }
    }

    /// Note one tick's changes.
    pub fn record(&mut self, changed: &[u32], owner: &[NationId], waste: &[Waste]) {
        for &cell in changed {
            if let Some(seen) = self.touched.get_mut(cell as usize)
                && !*seen
            {
                *seen = true;
                self.pending.push(cell);
            }
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(FRAME_TICKS) {
            self.close(owner, waste);
        }
    }

    /// End the current frame, as when the match is over.
    pub fn close(&mut self, owner: &[NationId], waste: &[Waste]) {
        for cell in self.pending.drain(..) {
            let i = cell as usize;
            self.touched[i] = false;
            self.changes.push(pack(cell, owner[i], waste[i] as u8));
        }
        self.ends.push(self.changes.len());
    }

    pub fn frames(&self) -> usize {
        self.ends.len()
    }

    pub fn bytes(&self) -> usize {
        (self.start.len() + self.changes.len()) * 4 + self.ends.len() * size_of::<usize>()
    }

    fn frame(&self, index: usize) -> &[u32] {
        let from = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.changes[from..self.ends[index]]
    }
}

/// Playback position over a [`Recorder`], with its own copy of the grids.
pub struct Playback {
    pub owner: Vec<u8>,
    pub waste: Vec<u8>,
    /// Cells changed since [`Playback::taken`] was last called.
    pub changed: Vec<u32>,
    /// Frames applied.
    pub at: usize,
}

impl Playback {
    pub fn new(recorder: &Recorder) -> Self {
        let cells = recorder.touched.len();
        let mut playback = Self {
            owner: vec![0; cells],
            waste: vec![0; cells],
            changed: Vec::new(),
            at: 0,
        };
        playback.rewind(recorder);
        playback
    }

    fn apply(&mut self, packed: u32) {
        let i = (packed & 0x00FF_FFFF) as usize;
        self.owner[i] = (packed >> 24) as u8 & 63;
        self.waste[i] = (packed >> 30) as u8;
        self.changed.push(i as u32);
    }

    fn rewind(&mut self, recorder: &Recorder) {
        for i in 0..self.owner.len() {
            if self.owner[i] != 0 || self.waste[i] != 0 {
                self.owner[i] = 0;
                self.waste[i] = 0;
                self.changed.push(i as u32);
            }
        }
        for &packed in &recorder.start {
            self.apply(packed);
        }
        self.at = 0;
    }

    /// Move to having applied `frame` frames.
    pub fn seek(&mut self, recorder: &Recorder, frame: usize) {
        let frame = frame.min(recorder.frames());
        if frame < self.at {
            self.rewind(recorder);
        }
        while self.at < frame {
            for &packed in recorder.frame(self.at) {
                self.apply(packed);
            }
            self.at += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_what_was_recorded_forwards_and_back() {
        let mut owner = vec![0u8; 16];
        let mut waste = vec![Waste::None; 16];
        owner[0] = 1;
        let mut recorder = Recorder::new(&owner, &waste);
        let mut history = vec![owner.clone()];
        for tick in 0..40u32 {
            let cell = (tick % 15 + 1) as usize;
            owner[cell] = (tick % 3) as u8 + 1;
            if tick == 25 {
                waste[cell] = Waste::Nuclear;
                owner[cell] = 0;
            }
            recorder.record(&[cell as u32, cell as u32], &owner, &waste);
            if (u64::from(tick) + 1).is_multiple_of(FRAME_TICKS) {
                history.push(owner.clone());
            }
        }
        assert_eq!(recorder.frames(), 4);
        let mut playback = Playback::new(&recorder);
        for frame in [0, 2, 4, 1, 3] {
            playback.seek(&recorder, frame);
            assert_eq!(playback.owner, history[frame], "frame {frame}");
        }
        playback.seek(&recorder, 99);
        assert_eq!(playback.at, 4);
        assert_eq!(playback.waste[11], Waste::Nuclear as u8);
    }
}
