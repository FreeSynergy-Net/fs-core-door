//! The rows of the deadline about workers that hang: refusal at the ceiling, the stuck count, and the bound on live workers.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use super::*;

#[test]
fn a_hanging_operator_is_a_refusal_at_the_ceiling_and_the_caller_is_free() {
    let release = Arc::new(AtomicBool::new(false));
    let d = deadline(hanging(&release), Truth::Yes, 2);
    let started = Instant::now();
    let refused = run(&d).expect_err("the operator hangs");
    let took = started.elapsed();
    release.store(true, Ordering::SeqCst);
    assert_eq!(refused.refusal_code(), RefusalCode::ModuleTimedOut);
    assert_eq!(refused.by(), &OperatorRef::door());
    assert!(took >= CEILING, "waited the whole ceiling: {took:?}");
    assert!(took < CEILING * 20, "and not much more: {took:?}");
}

#[test]
fn a_worker_that_finishes_late_stops_being_counted_as_stuck() {
    let release = Arc::new(AtomicBool::new(false));
    let d = deadline(hanging(&release), Truth::Yes, 2);
    assert!(run(&d).is_err());
    assert_eq!(d.stuck(), 1);
    release.store(true, Ordering::SeqCst);
    wait_for(|| d.stuck() == 0);
}

#[test]
fn too_many_live_workers_refuse_without_starting_another() {
    let release = Arc::new(AtomicBool::new(false));
    let d = deadline(hanging(&release), Truth::Yes, 2);
    assert!(run(&d).is_err());
    assert!(run(&d).is_err());
    assert_eq!((d.live(), d.stuck()), (2, 2));
    let started = Instant::now();
    let refused = run(&d).expect_err("over the bound");
    assert_eq!(refused.refusal_code(), RefusalCode::ModuleTimedOut);
    assert!(
        started.elapsed() < CEILING,
        "refused at once, no thread and no wait"
    );
    assert_eq!(d.live(), 2, "no third worker was started");
    release.store(true, Ordering::SeqCst);
    wait_for(|| d.live() == 0 && d.stuck() == 0);
    assert!(run(&d).is_ok(), "the door answers again");
}

#[test]
fn many_callers_at_once_never_pass_the_bound_of_live_workers() {
    let release = Arc::new(AtomicBool::new(false));
    let mut ops = ModuleOperators::none();
    let calls = register(
        &mut ops,
        Mode::Hang(Arc::clone(&release)),
        scope(&["note.update"], &[]),
        BOUND,
    );
    let bound = 3;
    let d = Arc::new(deadline(ops, Truth::Yes, bound));
    let peak = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callers: Vec<_> = (0..16)
        .map(|_| {
            let (d, peak) = (Arc::clone(&d), Arc::clone(&peak));
            std::thread::spawn(move || {
                let answer = run(&d);
                peak.fetch_max(d.live(), Ordering::SeqCst);
                answer
            })
        })
        .collect();
    for caller in callers {
        let refused = caller.join().expect("no panic").expect_err("all refused");
        assert_eq!(refused.refusal_code(), RefusalCode::ModuleTimedOut);
    }
    assert!(
        peak.load(Ordering::SeqCst) <= bound,
        "live workers passed the bound"
    );
    assert!(
        calls.load(Ordering::SeqCst) as usize <= bound,
        "more operator calls than the bound: {}",
        calls.load(Ordering::SeqCst)
    );
    release.store(true, Ordering::SeqCst);
    wait_for(|| d.live() == 0 && d.stuck() == 0);
}

#[test]
fn a_restart_of_the_host_is_due_exactly_while_a_worker_is_stuck() {
    let release = Arc::new(AtomicBool::new(false));
    let d = deadline(hanging(&release), Truth::Yes, 2);
    assert!(!d.host_restart_due(), "nothing stuck at the start");
    assert!(run(&d).is_err());
    assert!(d.host_restart_due(), "one hanging worker: restart");
    release.store(true, Ordering::SeqCst);
    wait_for(|| !d.host_restart_due());
    assert!(!d.host_restart_due(), "the worker ended: no restart");
    let ok = deadline(ModuleOperators::none(), Truth::Yes, 2);
    assert!(run(&ok).is_ok());
    assert!(
        !ok.host_restart_due(),
        "a good step never asks for a restart"
    );
}
