//! Fixed-step timing: real time in, whole simulation ticks out.

use salient_sim::balance::DT;

/// Speeds the player can choose between; 0 is paused.
pub const SPEEDS: [u32; 4] = [0, 1, 2, 4];
/// Most ticks run for one frame. A longer stall is forgotten, not repaid.
pub const MAX_TICKS_PER_FRAME: u32 = 6;

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    pub speed: u32,
    /// The speed to return to after a pause.
    resume: u32,
    owed: f32,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            speed: 1,
            resume: 1,
            owed: 0.,
        }
    }
}

impl Clock {
    pub fn set_speed(&mut self, speed: u32) {
        if speed != 0 {
            self.resume = speed;
        }
        self.speed = speed;
    }

    pub fn toggle_pause(&mut self) {
        self.set_speed(if self.speed == 0 { self.resume } else { 0 });
    }

    pub fn faster(&mut self, by: i32) {
        let at = SPEEDS.iter().position(|&s| s == self.speed).unwrap_or(1) as i32;
        let next = (at + by).clamp(0, SPEEDS.len() as i32 - 1);
        self.set_speed(SPEEDS[next as usize]);
    }

    /// The ticks due after `dt` real seconds.
    pub fn advance(&mut self, dt: f32) -> u32 {
        if self.speed == 0 || !dt.is_finite() || dt <= 0. {
            return 0;
        }
        self.owed += dt * self.speed as f32;
        // A hair of slack so that exact multiples of the tick are not lost.
        let due = ((self.owed + 1e-5) / DT) as u32;
        if due > MAX_TICKS_PER_FRAME {
            self.owed = 0.;
            return MAX_TICKS_PER_FRAME;
        }
        self.owed = (self.owed - due as f32 * DT).max(0.);
        due
    }

    /// How far real time is into the next tick, 0 to 1.
    pub fn fraction(&self) -> f32 {
        (self.owed / DT).clamp(0., 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_ticks_a_second_times_the_speed() {
        for (speed, expected) in [(0, 0), (1, 10), (2, 20), (4, 40)] {
            let mut clock = Clock::default();
            clock.set_speed(speed);
            let ticks: u32 = (0..60).map(|_| clock.advance(1. / 60.)).sum();
            assert!(ticks.abs_diff(expected) <= 1, "{speed}x gave {ticks}");
        }
    }

    #[test]
    fn a_stall_is_bounded_and_not_repaid() {
        let mut clock = Clock::default();
        assert_eq!(clock.advance(30.), MAX_TICKS_PER_FRAME);
        assert_eq!(clock.advance(0.001), 0);
    }

    #[test]
    fn pause_returns_to_the_old_speed() {
        let mut clock = Clock::default();
        clock.faster(1);
        clock.toggle_pause();
        assert_eq!(clock.speed, 0);
        clock.toggle_pause();
        assert_eq!(clock.speed, 2);
        clock.faster(9);
        assert_eq!(clock.speed, 4);
    }
}
