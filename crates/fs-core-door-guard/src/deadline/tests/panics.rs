//! The rows of the deadline about panics: a worker that dies late gives its slot back, and a panic is a refusal, never a hang.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::*;

#[test]
fn a_worker_that_panics_after_its_deadline_still_gives_its_slot_back() {
    // The stopwatch holds the worker until released and then panics: the worker is stuck (late), then dies.
    struct Hold(Arc<AtomicBool>);
    impl Stopwatch for Hold {
        fn elapsed(&self) -> Duration {
            while !self.0.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            panic!("the stopwatch panics late")
        }
    }
    let release = Arc::new(AtomicBool::new(false));
    let mut ops = ModuleOperators::none();
    register(
        &mut ops,
        Mode::Say(Truth::Yes),
        scope(&["note.update"], &[]),
        BOUND,
    );
    let d = deadline(ops, Truth::Yes, 1);
    let refused = d
        .judge(
            Arc::new(Empty),
            Arc::new(who()),
            mark(),
            target("note.update", "Note"),
            Arc::new(Hold(Arc::clone(&release))),
        )
        .expect_err("held past the ceiling");
    assert_eq!(refused.refusal_code(), RefusalCode::ModuleTimedOut);
    assert_eq!((d.live(), d.stuck()), (1, 1));
    release.store(true, Ordering::SeqCst);
    wait_for(|| d.live() == 0 && d.stuck() == 0);
    assert!(run(&d).is_ok(), "the slot is free again");
}

#[test]
fn a_panic_of_a_module_operator_stays_the_chains_own_refusal() {
    let mut ops = ModuleOperators::none();
    register(&mut ops, Mode::Panic, scope(&["note.update"], &[]), BOUND);
    let d = deadline(ops, Truth::Yes, 2);
    let refused = run(&d).expect_err("the operator panics");
    assert_eq!(refused.refusal_code(), RefusalCode::ModuleFailed);
    assert_ne!(
        refused.by(),
        &OperatorRef::door(),
        "it names the operator, not the door"
    );
    assert_eq!(d.stuck(), 0);
}

#[test]
fn a_panic_outside_the_operators_is_a_refusal_not_a_hang() {
    // The chain catches the panic of a module operator itself; a panic of the host's stopwatch is outside that, and kills the worker.
    struct Boom;
    impl Stopwatch for Boom {
        fn elapsed(&self) -> Duration {
            panic!("the stopwatch panics")
        }
    }
    let mut ops = ModuleOperators::none();
    register(
        &mut ops,
        Mode::Say(Truth::Yes),
        scope(&["note.update"], &[]),
        BOUND,
    );
    let d = deadline(ops, Truth::Yes, 2);
    let started = Instant::now();
    let refused = d
        .judge(
            Arc::new(Empty),
            Arc::new(who()),
            mark(),
            target("note.update", "Note"),
            Arc::new(Boom),
        )
        .expect_err("the worker died");
    assert_eq!(refused.refusal_code(), RefusalCode::GuardFailed);
    assert!(
        started.elapsed() < CEILING,
        "the dead worker is noticed at once"
    );
    assert_eq!(d.stuck(), 0);
}
