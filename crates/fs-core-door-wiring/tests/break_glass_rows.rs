//! Rows of the break-glass reopen: it never turns open into stopped, and a missing, loose or foreign file leaves a stop in force.
//!
//! Pattern: Test rows over a fake inner source. That a root-owned file under the system place reopens exactly the stop it names is proven
//! on the installed layout (the file must be root-owned: a test cannot make one).

#![cfg(unix)]

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use fs_core_door_signing::FileFacts;
use fs_core_door_guard::{StopReading, StopScope, StopSource, StopState, StopUnreadable};
use fs_core_door_wiring::{BreakGlassAudit, BreakGlassStop};

struct Inner(StopState, u64);
impl StopSource for Inner {
    fn reading(&self) -> Result<StopReading, StopUnreadable> {
        Ok(StopReading {
            state: self.0,
            age: Duration::ZERO,
            id: self.1,
        })
    }
}

struct Unreadable;
impl StopSource for Unreadable {
    fn reading(&self) -> Result<StopReading, StopUnreadable> {
        Err(StopUnreadable)
    }
}

#[derive(Default)]
struct Audit(Mutex<Vec<u64>>);
impl BreakGlassAudit for &Audit {
    fn reopened(&self, id: u64, _: &Path, _: &FileFacts) {
        self.0.lock().unwrap().push(id);
    }
}

fn state_of(inner: impl StopSource, audit: &Audit, file: &str) -> Result<StopState, StopUnreadable> {
    BreakGlassStop::new(inner, file, audit)
        .reading()
        .map(|reading| reading.state)
}

#[test]
fn an_open_door_stays_open_and_a_stop_stays_in_force_without_a_trusted_file() {
    let audit = Audit::default();
    let stopped = StopState::Stopped(StopScope::All);
    assert_eq!(
        state_of(Inner(StopState::Open, 0), &audit, "/nonexistent/break-glass"),
        Ok(StopState::Open)
    );
    for file in ["/nonexistent/break-glass", "/tmp/break-glass", "relative/break-glass"] {
        assert_eq!(state_of(Inner(stopped, 7), &audit, file), Ok(stopped), "{file}");
    }
    assert!(audit.0.lock().unwrap().is_empty());
}

#[test]
fn an_unreadable_stop_stays_unreadable_whatever_a_file_says() {
    let audit = Audit::default();
    assert_eq!(
        state_of(Unreadable, &audit, "/nonexistent/break-glass"),
        Err(StopUnreadable)
    );
}
