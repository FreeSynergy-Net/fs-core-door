//! The rows of the deadline: a hanging operator is a refusal at the ceiling, stuck workers are counted and bounded, a good step is not
//! slowed, and the door's own answers pass through unchanged.
//!
//! Pattern: Template Method over the fakes of the chain rows plus one operator that hangs until it is released.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::*;
use crate::{ModuleOperators, Truth};

use crate::chain_fakes::*;

pub(super) const CEILING: Duration = Duration::from_millis(60);

pub(super) fn deadline(ops: ModuleOperators, floor: Truth, max_live: usize) -> Deadline {
    let limits = DeadlineLimits::new(CEILING, max_live).expect("in range");
    Deadline::new(Arc::new(chain(floor, ops)), limits)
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
fn the_slot_count_is_the_data_given_and_nothing_else() {
    // No constant of the code sets the bound: the same limits with another count give another bound (a mutant with a fixed count fails).
    for bound in [1, 3, 7] {
        let release = Arc::new(AtomicBool::new(false));
        let d = deadline(hanging(&release), Truth::Yes, bound);
        for _ in 0..bound {
            assert!(run(&d).is_err());
        }
        assert_eq!(d.live(), bound, "exactly the stated number of workers");
        release.store(true, std::sync::atomic::Ordering::SeqCst);
        wait_for(|| d.live() == 0 && d.stuck() == 0);
    }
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
mod slot;
