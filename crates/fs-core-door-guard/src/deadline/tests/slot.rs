//! The rows of the stuck count: a slot gives back exactly what was counted, whichever side comes first.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

use super::*;

fn slot_of(
    state: u8,
    live: usize,
    stuck: usize,
) -> (Slot, Arc<AtomicUsize>, Arc<AtomicUsize>, Arc<AtomicU8>) {
    let (live, stuck) = (
        Arc::new(AtomicUsize::new(live)),
        Arc::new(AtomicUsize::new(stuck)),
    );
    let state = Arc::new(AtomicU8::new(state));
    let slot = Slot {
        live: Arc::clone(&live),
        stuck: Arc::clone(&stuck),
        state: Arc::clone(&state),
    };
    (slot, live, stuck, state)
}

#[test]
fn a_slot_that_ends_while_running_marks_done_and_a_later_late_mark_counts_nothing() {
    // The worker died before it marked itself (a panic between its answer and the mark): the drop marks it done.
    let (slot, live, stuck, state) = slot_of(RUNNING, 1, 0);
    drop(slot);
    assert_eq!(state.load(Ordering::SeqCst), DONE);
    assert_eq!(live.load(Ordering::SeqCst), 0);
    assert!(!mark_late(&stuck, &state), "a finished worker is not late");
    assert_eq!(
        stuck.load(Ordering::SeqCst),
        0,
        "and is not counted stuck, for good"
    );
}

#[test]
fn a_slot_that_ends_late_gives_back_the_stuck_count_once() {
    let (slot, live, stuck, state) = slot_of(LATE, 1, 1);
    drop(slot);
    assert_eq!(
        (live.load(Ordering::SeqCst), stuck.load(Ordering::SeqCst)),
        (0, 0)
    );
    assert_eq!(
        state.load(Ordering::SeqCst),
        LATE,
        "a late mark is not overwritten"
    );
}

#[test]
fn the_end_of_a_worker_and_the_late_mark_of_the_caller_race_without_a_stuck_leftover() {
    // The two sides at the same moment, many times over: whichever wins, the stuck count ends at zero and the slot is back.
    for _ in 0..500 {
        let (slot, live, stuck, state) = slot_of(RUNNING, 1, 0);
        let gate = Arc::new(Barrier::new(2));
        let worker = {
            let gate = Arc::clone(&gate);
            std::thread::spawn(move || {
                gate.wait();
                drop(slot);
            })
        };
        gate.wait();
        let _ = mark_late(&stuck, &state);
        worker.join().expect("no panic");
        assert_eq!(
            stuck.load(Ordering::SeqCst),
            0,
            "no stuck count is left over"
        );
        assert_eq!(live.load(Ordering::SeqCst), 0);
    }
}
