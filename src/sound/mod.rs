//! Sound: a mostly silent map room. Ambience appears only close over the
//! ground, events are objects on the table, and a MIRV silences everything.
//!
//! What should be heard is decided by plain code ([`mix`] for the ambience,
//! [`cues`] for events, [`director`] joining them); playing it is apart from
//! that ([`mixer`], [`device`]). The simulation is only ever read.

pub mod analysis;
pub mod bank;
pub mod clip;
pub mod cues;
pub mod device;
pub mod director;
pub mod mix;
pub mod mixer;
pub mod synth;
#[cfg(test)]
mod tests;
pub mod view;

pub use cues::Touch;
pub use director::{Director, Moment};

/// Steps on each volume control.
pub const STEPS: u8 = 10;

/// A volume the player sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Ambience,
    Events,
    Alarms,
}

/// The player's settings, each 0 to [`STEPS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volumes {
    pub ambience: u8,
    pub events: u8,
    pub alarms: u8,
    pub muted: bool,
}

impl Default for Volumes {
    fn default() -> Self {
        Self {
            ambience: 8,
            events: 8,
            alarms: 8,
            muted: false,
        }
    }
}

impl Volumes {
    pub fn level(&self, channel: Channel) -> u8 {
        match channel {
            Channel::Ambience => self.ambience,
            Channel::Events => self.events,
            Channel::Alarms => self.alarms,
        }
    }

    pub fn nudge(&mut self, channel: Channel, by: i8) {
        let level = match channel {
            Channel::Ambience => &mut self.ambience,
            Channel::Events => &mut self.events,
            Channel::Alarms => &mut self.alarms,
        };
        *level = level.saturating_add_signed(by).min(STEPS);
    }

    /// The factor a bus is played at. The steps are squared, so that they
    /// sound more nearly even.
    pub fn gain(&self, bus: mixer::Bus) -> f32 {
        if self.muted {
            return 0.;
        }
        let level = match bus {
            mixer::Bus::Ambience => self.ambience,
            mixer::Bus::Events => self.events,
            mixer::Bus::Alarms => self.alarms,
        };
        // The default step is unity.
        let x = f32::from(level.min(STEPS)) / 8.;
        x * x
    }
}
