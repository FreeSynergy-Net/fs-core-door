//! The narrow port through which the guard module asks the door to raise the rights epoch.
//!
//! Pattern: Capability object over [`EpochRaiser`] (tighten only). It has NO argument that names a number or a target: the door picks the
//! number (the raiser counts), the caller names only a reason. It is built here, at wiring time, and handed to the guard module's entry
//! and to nobody else, so "who may call it" is decided by who holds it, never by a name in the call. Only a revoke or a stop uses it,
//! never a release (a release only widens through the registry revision).
//!
//! Rules: a STOP raises at once, never delayed and never counted against the rate bound. A REVOKE raises at once unless the last raise
//! was less than the gap ago; then it is folded into the next raise ([`NotRaised::Folded`]: the caller answers "not yet", the release
//! reads refused through the new registry revision, and [`EpochRequests::due`] raises once when the gap has passed). A raise that cannot be
//! signed is OWED: the next call, of any reason, retries it first.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::{EpochRaiser, EpochSink};

/// Why the epoch is asked for. The only two reasons there are.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EpochReason {
    /// A release was revoked.
    Revoke,
    /// The emergency stop was pulled.
    Stop,
}

/// The epoch did not rise (yet); the caller must NOT answer ok.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRaised {
    /// A revoke over the rate: folded into the next raise, which [`EpochRequests::due`] makes.
    Folded,
    /// The event could not be signed: the raise is owed and is retried first by the next call.
    Owed,
}

/// Where the door writes who asked and what came of it (the audit of the door; the asker is the guard module).
pub trait EpochAudit: Send + Sync {
    /// One request and its outcome.
    fn asked(&self, reason: EpochReason, raised: Result<(), NotRaised>);
}

#[derive(Default)]
struct State {
    owed: bool,
    folded: bool,
    last_raise: Option<Duration>,
}

/// The port. `gap` is the shortest time between two raises that a revoke may cause.
pub struct EpochRequests<'a> {
    raiser: &'a dyn EpochRaiser,
    sink: &'a dyn EpochSink,
    audit: &'a dyn EpochAudit,
    gap: Duration,
    state: Mutex<State>,
}

impl<'a> EpochRequests<'a> {
    /// A port over the door's own raiser and sink.
    #[must_use]
    pub fn new(
        raiser: &'a dyn EpochRaiser,
        sink: &'a dyn EpochSink,
        audit: &'a dyn EpochAudit,
        gap: Duration,
    ) -> Self {
        Self {
            raiser,
            sink,
            audit,
            gap,
            state: Mutex::new(State::default()),
        }
    }

    /// Asks for a raise at `now` (the host's monotonic reading).
    ///
    /// # Errors
    /// [`NotRaised`]: the caller answers not-ok; nothing is lost (owed or folded raises are made later).
    pub fn request(&self, reason: EpochReason, now: Duration) -> Result<(), NotRaised> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let over_rate = reason == EpochReason::Revoke
            && !state.owed
            && state
                .last_raise
                .is_some_and(|last| now.saturating_sub(last) < self.gap);
        let outcome = if over_rate {
            state.folded = true;
            Err(NotRaised::Folded)
        } else {
            self.raise(&mut state, now)
        };
        drop(state);
        self.audit.asked(reason, outcome);
        outcome
    }

    /// Makes the raise that was folded or owed, when the gap has passed (an owed raise needs no gap). Called by the host on its tick.
    ///
    /// # Errors
    /// [`NotRaised::Owed`] when the event cannot be signed.
    pub fn due(&self, now: Duration) -> Result<bool, NotRaised> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let waiting = state.owed || state.folded;
        let ripe = state.owed
            || state
                .last_raise
                .is_none_or(|last| now.saturating_sub(last) >= self.gap);
        if !waiting || !ripe {
            return Ok(false);
        }
        self.raise(&mut state, now).map(|()| true)
    }

    /// One raise: it covers every folded revoke and an owed raise too (one event, never two).
    fn raise(&self, state: &mut State, now: Duration) -> Result<(), NotRaised> {
        if let Ok(event) = self.raiser.raise() {
            state.owed = false;
            state.folded = false;
            state.last_raise = Some(now);
            self.sink.announce(&event);
            Ok(())
        } else {
            state.owed = true;
            Err(NotRaised::Owed)
        }
    }
}
