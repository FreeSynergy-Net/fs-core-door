//! The hard stop around the chain: a real deadline for the whole judging step.
//!
//! Pattern: Decorator over [`Chain`] with a Bulkhead. The chain measures a module operator's time bound only after it returned, so an
//! operator that never returns would stall the door. [`Deadline::judge`] runs the chain on a worker thread and waits at most the ceiling;
//! a step that is not done by then is a refusal (`ModuleTimedOut`, by the door) and the caller is free at once. The worker may still be
//! running. EVERY live worker (in flight or past its deadline) holds one of at most `max_live` slots, reserved BEFORE the thread is started
//! by a compare loop; when no slot is free the step is refused WITHOUT starting a thread. So the number of threads never passes the bound,
//! however many callers come at once, and a hanging operator is not retried in a hot loop. The worker gives its slot back in a drop guard,
//! also when it panics.
//!
//! Named limit: a thread cannot be killed from outside. A stuck worker keeps its stack until its operator returns; the bound on stuck
//! workers is the bound on that cost. An operator that never returns keeps a slot for the life of the process: the door's wiring must
//! restart the host of such a module when [`Deadline::host_restart_due`] says so.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use crate::{
    ActorFacts, Chain, DeadlineLimits, GuardRegistry, HighWaterMark, OperatorRef, Passed,
    RefusalCode, Refused, Stopwatch, Target,
};

const RUNNING: u8 = 0;
const DONE: u8 = 1;
const LATE: u8 = 2;

/// Pattern: Decorator - the chain with a hard deadline.
pub struct Deadline {
    chain: Arc<Chain>,
    ceiling: Duration,
    max_live: usize,
    live: Arc<AtomicUsize>,
    stuck: Arc<AtomicUsize>,
}

/// Pattern: RAII guard - the slot of one worker; dropped when the worker ends, also by a panic.
struct Slot {
    live: Arc<AtomicUsize>,
    stuck: Arc<AtomicUsize>,
    state: Arc<AtomicU8>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        // The worker ends here, whatever way (answer, panic): a worker that is not late is done. A late mark that came first is
        // undone by this worker; one that comes after the done mark is undone by the caller (see `mark_late`): each count is
        // given back exactly once.
        if self
            .state
            .compare_exchange(RUNNING, DONE, Ordering::SeqCst, Ordering::SeqCst)
            .is_err_and(|seen| seen == LATE)
        {
            self.stuck.fetch_sub(1, Ordering::SeqCst);
        }
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The caller's side at the ceiling: count the worker as stuck and mark it late. `false` when the worker had ended in between (it is
/// not stuck, the count is given back at once).
fn mark_late(stuck: &AtomicUsize, state: &AtomicU8) -> bool {
    stuck.fetch_add(1, Ordering::SeqCst);
    let late = state
        .compare_exchange(RUNNING, LATE, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok();
    if !late {
        stuck.fetch_sub(1, Ordering::SeqCst);
    }
    late
}

impl Deadline {
    /// The chain under `limits` (the time of one step and the bound on live workers, both data of the wiring's limits table).
    #[must_use]
    pub fn new(chain: Arc<Chain>, limits: DeadlineLimits) -> Self {
        Self {
            chain,
            ceiling: limits.ceiling(),
            max_live: limits.max_live(),
            live: Arc::new(AtomicUsize::new(0)),
            stuck: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// How many workers are past their deadline and still running.
    #[must_use]
    pub fn stuck(&self) -> usize {
        self.stuck.load(Ordering::SeqCst)
    }

    /// Whether the host of the stuck module must be restarted: any worker past its deadline holds a slot of the shared bound, and a
    /// hanging module that keeps its slots would fill the bound and block every other module. The guard only says it (a thread cannot
    /// be killed); the door's wiring calls this after each step, restarts the host and the slots return when the old workers end.
    #[must_use]
    pub fn host_restart_due(&self) -> bool {
        self.stuck() > 0
    }

    /// How many workers live now (in flight or stuck): never more than the bound.
    #[must_use]
    pub fn live(&self) -> usize {
        self.live.load(Ordering::SeqCst)
    }

    /// Reserve one slot, or `false` when the bound is reached (one atomic step, so no caller can pass the bound).
    fn reserve(&self) -> bool {
        let mut live = self.live.load(Ordering::SeqCst);
        loop {
            if live >= self.max_live {
                return false;
            }
            match self
                .live
                .compare_exchange(live, live + 1, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return true,
                Err(now) => live = now,
            }
        }
    }

    /// Judge one request within the deadline. The inputs are owned because the worker may outlive this call.
    ///
    /// # Errors
    /// [`Refused`]: the chain's own refusal; `ModuleTimedOut` (by the door) when the step did not finish in time or too many workers
    /// are stuck; `GuardFailed` (by the door) when the worker could not start or died. The caller outside the door hears the one equal
    /// refusal; these codes are for the audit.
    pub fn judge(
        &self,
        registry: Arc<dyn GuardRegistry>,
        facts: Arc<dyn ActorFacts>,
        mark: HighWaterMark,
        target: Target,
        watch: Arc<dyn Stopwatch>,
    ) -> Result<Passed, Refused> {
        let door = |code| Refused::new(OperatorRef::door(), code);
        if !self.reserve() {
            return Err(door(RefusalCode::ModuleTimedOut));
        }
        let state = Arc::new(AtomicU8::new(RUNNING));
        let (send, receive) = mpsc::sync_channel(1);
        let slot = Slot {
            live: Arc::clone(&self.live),
            stuck: Arc::clone(&self.stuck),
            state: Arc::clone(&state),
        };
        let chain = Arc::clone(&self.chain);
        let started = thread::Builder::new()
            .name("door-guard-chain".to_owned())
            .spawn(move || {
                let _slot = slot;
                let answer = chain.judge(&*registry, &*facts, &mark, &target, &*watch);
                let _ = send.send(answer);
            });
        if started.is_err() {
            // The closure (and with it the slot) is dropped when the spawn fails, which gives the slot back.
            return Err(door(RefusalCode::GuardFailed));
        }
        match receive.recv_timeout(self.ceiling) {
            Ok(answer) => answer,
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(door(RefusalCode::GuardFailed)),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !mark_late(&self.stuck, &state) {
                    // The worker finished between the timeout and now: it is not stuck, and its answer is waiting.
                    return receive
                        .try_recv()
                        .unwrap_or_else(|_| Err(door(RefusalCode::ModuleTimedOut)));
                }
                Err(door(RefusalCode::ModuleTimedOut))
            }
        }
    }
}

#[cfg(test)]
mod tests;
