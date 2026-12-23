//! Event-driven visual transitions. Time is supplied by the host for deterministic
//! tests and reduced-motion support; animation never changes layout constraints.
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Event {
    Enter,
    Exit,
    Hover,
    Leave,
    Press,
    Release,
    Click,
    Focus,
    Blur,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Easing {
    CubicBezier([f32; 4]),
    Linear,
    #[default]
    EaseOut,
    EaseInOut,
}

impl Easing {
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::CubicBezier([x1, y1, x2, y2]) => {
                if t <= 0.0 || t >= 1.0 {
                    return t;
                }
                let curve = |u: f32, a: f32, b: f32| {
                    3.0 * (1.0 - u) * (1.0 - u) * u * a + 3.0 * (1.0 - u) * u * u * b + u * u * u
                };
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..20 {
                    let u = (lo + hi) * 0.5;
                    if curve(u, x1, x2) < t {
                        lo = u;
                    } else {
                        hi = u;
                    }
                }
                curve((lo + hi) * 0.5, y1, y2)
            }
            Self::Linear => t,
            Self::EaseOut => 1.0 - (1.0 - t).powi(3),
            Self::EaseInOut => t * t * (3.0 - 2.0 * t),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    pub opacity: f32,
    pub offset: (f32, f32),
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            offset: (0.0, 0.0),
        }
    }
}

impl Effect {
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }
    pub fn offset(mut self, x: f32, y: f32) -> Self {
        self.offset = (x, y);
        self
    }
    fn mix(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            opacity: mix(self.opacity, to.opacity),
            offset: (
                mix(self.offset.0, to.offset.0),
                mix(self.offset.1, to.offset.1),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transition {
    pub duration: Duration,
    pub delay: Duration,
    pub easing: Easing,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            duration: Duration::from_millis(150),
            delay: Duration::ZERO,
            easing: Easing::EaseOut,
        }
    }
}

impl Transition {
    pub fn duration(mut self, value: Duration) -> Self {
        self.duration = value;
        self
    }
    pub fn delay(mut self, value: Duration) -> Self {
        self.delay = value;
        self
    }
    pub fn easing(mut self, value: Easing) -> Self {
        self.easing = value;
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Motion {
    from: Effect,
    to: Effect,
    started: Duration,
    transition: Transition,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            from: Effect::default(),
            to: Effect::default(),
            started: Duration::ZERO,
            transition: Transition::default(),
        }
    }
}

impl Motion {
    pub fn finish(&mut self) {
        self.from = self.to;
        self.transition.duration = Duration::ZERO;
        self.transition.delay = Duration::ZERO;
    }
    pub fn enter(from: Effect, now: Duration, transition: Transition) -> Self {
        Self {
            from,
            to: Effect::default(),
            started: now,
            transition,
        }
    }
    pub fn retarget(&mut self, target: Effect, now: Duration, transition: Transition) {
        self.from = self.sample(now, false);
        self.to = target;
        self.started = now;
        self.transition = transition;
    }
    pub fn sample(&self, now: Duration, reduced_motion: bool) -> Effect {
        if reduced_motion {
            return self.to;
        }
        let elapsed = now.saturating_sub(self.started);
        if elapsed < self.transition.delay {
            return self.from;
        }
        let elapsed = elapsed - self.transition.delay;
        let t = if self.transition.duration.is_zero() {
            1.0
        } else {
            elapsed.as_secs_f32() / self.transition.duration.as_secs_f32()
        };
        self.from.mix(self.to, self.transition.easing.sample(t))
    }
    pub fn active(&self, now: Duration, reduced_motion: bool) -> bool {
        !reduced_motion
            && self.from != self.to
            && now.saturating_sub(self.started)
                < self
                    .transition
                    .delay
                    .saturating_add(self.transition.duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_animates_from_the_declared_effect_to_the_resting_state() {
        let motion = Motion::enter(
            Effect::default().opacity(0.0),
            Duration::ZERO,
            Transition::default()
                .duration(Duration::from_millis(100))
                .easing(Easing::Linear),
        );
        assert_eq!(motion.sample(Duration::ZERO, false).opacity, 0.0);
        assert_eq!(motion.sample(Duration::from_millis(50), false).opacity, 0.5);
        assert_eq!(motion.sample(Duration::ZERO, true).opacity, 1.0);
    }
    #[test]
    fn delay_retarget_and_reduced_motion_are_deterministic() {
        let mut motion = Motion::default();
        let timing = Transition::default()
            .duration(Duration::from_millis(200))
            .delay(Duration::from_millis(100))
            .easing(Easing::Linear);
        motion.retarget(
            Effect::default().opacity(0.0).offset(10.0, 0.0),
            Duration::ZERO,
            timing,
        );
        assert_eq!(motion.sample(Duration::from_millis(50), false).opacity, 1.0);
        assert_eq!(
            motion.sample(Duration::from_millis(200), false).opacity,
            0.5
        );
        assert_eq!(motion.sample(Duration::from_millis(200), true).opacity, 0.0);
        motion.retarget(
            Effect::default(),
            Duration::from_millis(200),
            timing.delay(Duration::ZERO),
        );
        assert_eq!(
            motion.sample(Duration::from_millis(200), false).opacity,
            0.5
        );
        assert_eq!(
            motion.sample(Duration::from_millis(400), false),
            Effect::default()
        );
        assert!(!motion.active(Duration::from_millis(400), false));
    }
}
