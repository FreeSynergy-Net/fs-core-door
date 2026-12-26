//! The identity of the program a measured process runs.
//!
//! Pattern: Value Object. It is made by the measurement of the process (a later head), never from a name a process gives about itself.

use fs_core_contract::PeerFacts;

/// The program of a process: the canonical path of the installed file and the device and inode that were judged when it was
/// measured. The path is the identity of the seat record; the device and inode only detect a swap during the check.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageId {
    /// The canonical path of the installed file.
    pub path: String,
    /// The device of the judged file.
    pub device: u64,
    /// The inode of the judged file.
    pub inode: u64,
}

/// What the door measured of a process' program. The real measurement (pidfd, `/proc/<pid>/exe`, the trusted-path check, the
/// deleted-file test) is a later head; a measurement that fails gives `None` and the process gets no seat.
pub trait PeerImages {
    /// The image of the measured peer, or `None` when it could not be measured or is not a trusted installed file.
    fn image_of(&self, peer: &PeerFacts) -> Option<ImageId>;
}
