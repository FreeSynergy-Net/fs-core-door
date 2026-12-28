//! The break-glass reopen: a root-owned file on this machine reopens ONE named stop when no module can.
//!
//! Pattern: Decorator of the read-only port [`StopSource`]. It can only turn "stopped" into "open", never the other way, and only when the
//! file names the id of the stop that is pulled right now: a file left behind from an earlier stop never reopens a later one (the ids only
//! grow). The file is read at every reading through the one trusted reader of the door (root-owned, no group or other rights, judged by handle
//! under the system place, one bound); any problem with it (missing, loose, wrong format, another id) leaves the inner reading as it is,
//! which is the safe side. Every reopen goes to the audit with the id and the path.
//!
//! ```toml
//! format = "fs-break-glass/1"
//! stop = 7          # the id of the stop to reopen (the id of the stop log line)
//! ```

use std::path::PathBuf;

use fs_core_door_guard::{StopReading, StopSource, StopState, StopUnreadable};
use fs_core_door_signing::read_trusted_toml;
use fs_core_os::PathFloor;
use serde::Deserialize;

/// The format key of the file.
pub const FORMAT: &str = "fs-break-glass/1";

/// The longest file, in bytes.
const MAX_FILE: u64 = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code, reason = "the format key is checked by the reader")]
    format: String,
    stop: u64,
}

/// The audit of a reopen: one line each time the file reopened a stop.
pub trait BreakGlassAudit: Send + Sync {
    /// The file `path` reopened the stop `id`.
    fn reopened(&self, id: u64, path: &std::path::Path);
}

/// A stop source that the break-glass file can reopen.
pub struct BreakGlassStop<S, A> {
    inner: S,
    file: PathBuf,
    audit: A,
}

impl<S, A> BreakGlassStop<S, A> {
    /// The decorator over `inner`, with the file at `file` (a path below the system data place: any other path is refused by the reader and
    /// reopens nothing).
    #[must_use]
    pub fn new(inner: S, file: impl Into<PathBuf>, audit: A) -> Self {
        Self {
            inner,
            file: file.into(),
            audit,
        }
    }
}

impl<S: StopSource, A: BreakGlassAudit> StopSource for BreakGlassStop<S, A> {
    fn reading(&self) -> Result<StopReading, StopUnreadable> {
        let reading = self.inner.reading()?;
        if !matches!(reading.state, StopState::Stopped(_)) {
            return Ok(reading);
        }
        let floor = PathFloor::System {
            anchors: vec![PathBuf::from(fs_core_os::SYSTEM_DATA)],
        };
        let named = read_trusted_toml::<File>(&self.file, &floor, FORMAT, MAX_FILE)
            .ok()
            .map(|file| file.stop);
        if named == Some(reading.id) && reading.id != 0 {
            self.audit.reopened(reading.id, &self.file);
            return Ok(StopReading {
                state: StopState::Open,
                ..reading
            });
        }
        Ok(reading)
    }
}
