//! The two switches an AI session depends on, read LIVE.
//!
//! Pattern: Port (read-only). `fs.mcp.enabled` is a human-only setting, "STOP AI" is the user's emergency switch; both are read at
//! every login and at every check, never cached in a session, so the switch takes effect on the next call.

/// A switch could not be read: the answer is "closed".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwitchesFailure;

/// The live switches.
pub trait Switches {
    /// Whether `fs.mcp.enabled` is on.
    ///
    /// # Errors
    /// [`SwitchesFailure`] when it cannot be read.
    fn mcp_enabled(&self) -> Result<bool, SwitchesFailure>;

    /// Whether "STOP AI" is pulled (no AI seat answers at all).
    ///
    /// # Errors
    /// [`SwitchesFailure`] when it cannot be read.
    fn stop_ai(&self) -> Result<bool, SwitchesFailure>;
}
