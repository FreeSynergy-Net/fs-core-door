//! The two limits of the deadline: the time of one step and the number of workers, both data.
//!
//! Pattern: Value Object - the limits are read by the door's wiring from its limits table; the code states only the ceilings above which
//! a value is refused (never clamped), so a wrong table can neither switch the deadline off nor start a thread without a bound.

use std::time::Duration;

/// The longest deadline of one step: it must cover every operator of the chain, each within its own bound (at most two seconds).
pub const DEADLINE_CEILING: Duration = Duration::from_secs(10);
/// The most workers (in flight or stuck) that the limits may allow; a larger value is refused.
pub const MAX_LIVE_CEILING: usize = 64;

/// Pattern: Value Object - the time of one step and the bound on live workers, validated once. There is no default: the wiring states
/// both from its limits table (the bound sized to the serving concurrency of the door, because it also caps calls in flight).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeadlineLimits {
    ceiling: Duration,
    max_live: usize,
}

impl DeadlineLimits {
    /// Limits of `ceiling` (at least one millisecond and at most [`DEADLINE_CEILING`]) and `max_live` workers (at least one and at most
    /// [`MAX_LIVE_CEILING`]).
    ///
    /// `None` when a value is out of range: refused, never clamped.
    #[must_use]
    pub fn new(ceiling: Duration, max_live: usize) -> Option<Self> {
        let time_ok = ceiling >= Duration::from_millis(1) && ceiling <= DEADLINE_CEILING;
        let live_ok = (1..=MAX_LIVE_CEILING).contains(&max_live);
        (time_ok && live_ok).then_some(Self { ceiling, max_live })
    }

    /// The longest time of one step.
    #[must_use]
    pub fn ceiling(&self) -> Duration {
        self.ceiling
    }

    /// The most workers (in flight or stuck) at once.
    #[must_use]
    pub fn max_live(&self) -> usize {
        self.max_live
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_out_of_range_is_refused_never_clamped() {
        let ok = Duration::from_millis(60);
        assert!(DeadlineLimits::new(Duration::ZERO, 2).is_none());
        assert!(DeadlineLimits::new(DEADLINE_CEILING + Duration::from_millis(1), 2).is_none());
        assert!(DeadlineLimits::new(ok, 0).is_none());
        assert!(DeadlineLimits::new(ok, MAX_LIVE_CEILING + 1).is_none());
        assert!(DeadlineLimits::new(ok, usize::MAX).is_none());
    }

    #[test]
    fn the_edges_of_the_range_are_accepted_and_read_back() {
        let low = DeadlineLimits::new(Duration::from_millis(1), 1).expect("low edge");
        assert_eq!(
            (low.ceiling(), low.max_live()),
            (Duration::from_millis(1), 1)
        );
        let high = DeadlineLimits::new(DEADLINE_CEILING, MAX_LIVE_CEILING).expect("high edge");
        assert_eq!(
            (high.ceiling(), high.max_live()),
            (DEADLINE_CEILING, MAX_LIVE_CEILING)
        );
    }
}
