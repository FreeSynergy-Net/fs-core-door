//! The rows of the deadline: a hanging operator is a refusal at the ceiling, stuck workers are counted and bounded, a good step is not
//! slowed, and the door's own answers pass through unchanged.
//!
//! Pattern: Template Method over the fakes of the chain rows plus one operator that hangs until it is released.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;
use crate::{Chain, Evaluator, ModuleOperators, Truth};

use crate::chain_fakes::*;

pub(super) const CEILING: Duration = Duration::from_millis(60);

pub(super) fn deadline(ops: ModuleOperators, floor: Truth, max_live: usize) -> Deadline {
    Deadline::with_max_live(Arc::new(chain(floor, ops)), CEILING, max_live).expect("in range")
}

pub(super) fn run(d: &Deadline) -> Result<Passed, Refused> {
    d.judge(
        Arc::new(Empty),
        Arc::new(who()),
        mark(),
        target("note.update", "Note"),
        Arc::new(quick()),
    )
}

pub(super) fn hanging(release: &Arc<AtomicBool>) -> ModuleOperators {
    let mut ops = ModuleOperators::none();
    register(
        &mut ops,
        Mode::Hang(Arc::clone(release)),
        scope(&["note.update"], &[]),
        BOUND,
    );
    ops
}

pub(super) fn wait_for(what: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !what() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(what(), "the condition did not come in time");
}

#[test]
fn a_ceiling_out_of_range_is_refused_never_clamped() {
    let chain = Arc::new(Chain::new(
        Evaluator::new(Box::new(Floor(Truth::Yes))),
        ModuleOperators::none(),
    ));
    assert!(Deadline::new(Arc::clone(&chain), Duration::ZERO).is_none());
    assert!(
        Deadline::new(
            Arc::clone(&chain),
            DEADLINE_CEILING + Duration::from_millis(1)
        )
        .is_none()
    );
    assert!(Deadline::with_max_live(Arc::clone(&chain), CEILING, 0).is_none());
    assert!(Deadline::new(chain, DEADLINE_CEILING).is_some());
}

#[test]
fn a_good_step_passes_and_a_doors_no_is_the_doors_own() {
    let ok = deadline(ModuleOperators::none(), Truth::Yes, 2);
    assert!(run(&ok).is_ok());
    let no = deadline(ModuleOperators::none(), Truth::No, 2);
    let refused = run(&no).expect_err("the floor says no");
    assert_eq!(refused.refusal_code(), RefusalCode::FloorRefused);
    assert_eq!(ok.stuck(), 0);
}

mod hanging;
mod panics;
