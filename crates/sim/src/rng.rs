//! A small seedable generator (SplitMix64). The same seed yields the same
//! sequence on every platform. Not suitable for cryptography.

const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rng {
    state: u64,
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(GAMMA);
        mix(self.state)
    }

    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    /// Uniform in `[0, 1)`.
    pub fn next_f32(&mut self) -> f32 {
        // 24 bits is all an f32 holds exactly, so this can never round up to 1.
        (self.next_u32() >> 8) as f32 / (1 << 24) as f32
    }

    /// Uniform in `low..high`, without modulo bias (Lemire's method).
    ///
    /// # Panics
    /// If the range is empty.
    pub fn range(&mut self, low: u32, high: u32) -> u32 {
        assert!(low < high, "empty range {low}..{high}");
        let span = high - low;
        // Reject the few draws that would favour some results over others.
        let reject_below = span.wrapping_neg() % span;
        loop {
            let product = u64::from(self.next_u32()) * u64::from(span);
            if product as u32 >= reject_below {
                return low + (product >> 32) as u32;
            }
        }
    }

    /// An independent generator for substream `stream`, derived from the
    /// current state without advancing it. Give each system its own stream so
    /// extra draws in one do not shift another.
    pub fn fork(&self, stream: u64) -> Self {
        Self::new(mix(mix(self.state) ^ mix(stream.wrapping_add(GAMMA))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take(mut rng: Rng) -> [u64; 8] {
        std::array::from_fn(|_| rng.next_u64())
    }

    #[test]
    fn matches_the_reference_splitmix64_sequence() {
        let mut rng = Rng::new(0);
        assert_eq!(rng.next_u64(), 0xE220_A839_7B1D_CDAF);
        assert_eq!(rng.next_u64(), 0x6E78_9E6A_A1B9_65F4);
        assert_eq!(rng.next_u64(), 0x06C4_5D18_8009_454F);
    }

    #[test]
    fn floats_fill_the_half_open_unit_interval() {
        let mut rng = Rng::new(7);
        let mut sum = 0.;
        for _ in 0..100_000 {
            let value = rng.next_f32();
            assert!((0. ..1.).contains(&value));
            sum += f64::from(value);
        }
        assert!((sum / 100_000. - 0.5).abs() < 0.01);
    }

    #[test]
    fn range_covers_exactly_the_requested_values() {
        let mut rng = Rng::new(11);
        let mut seen = [0; 5];
        for _ in 0..5_000 {
            seen[(rng.range(10, 15) - 10) as usize] += 1;
        }
        assert!(seen.iter().all(|&n| (850..1150).contains(&n)), "{seen:?}");
        assert_eq!(rng.range(u32::MAX - 1, u32::MAX), u32::MAX - 1);
    }

    #[test]
    fn range_has_no_modulo_bias() {
        // With this span a plain `next_u32() % span` would land in the lowest
        // third half of the time instead of a third of the time.
        let mut rng = Rng::new(3);
        let low = (0..30_000)
            .filter(|_| rng.range(0, 3 << 30) < 1 << 30)
            .count();
        assert!((9_500..10_500).contains(&low), "{low}");
    }

    #[test]
    #[should_panic(expected = "empty range")]
    fn empty_range_is_rejected() {
        Rng::new(0).range(4, 4);
    }

    #[test]
    fn forks_are_repeatable_distinct_and_leave_the_parent_alone() {
        let parent = Rng::new(42);
        assert_eq!(take(parent.fork(1)), take(parent.fork(1)));
        assert_ne!(take(parent.fork(1)), take(parent.fork(2)));
        assert_ne!(take(parent.fork(0)), take(parent.clone()));
        assert_ne!(take(parent.fork(1)), take(Rng::new(43).fork(1)));
        assert_eq!(parent, Rng::new(42));
    }
}
