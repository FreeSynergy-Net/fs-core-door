//! The epoch store on key files: one NEW file per epoch value, never overwritten, never deleted.
//!
//! Pattern: Append-only log as a Memento store. The epoch `n` of a seat is the file `epoch.<seat>.<n>` in the private folder of the
//! door; the epoch of a seat is the highest `n` that exists. A name is created once and refused when it is there (the key-file part
//! never overwrites), so a write is a compare-and-swap by construction: two writers of the same `n` cannot both succeed, a lower
//! number can never be stored again, and nothing here deletes a file, also not when a seat is deleted: a seat that registers again
//! reads the epoch it had and never a lower one. Reading is a search for the end of the run of files (exponential, then binary), so
//! it needs only "is there" and the part answering `Gone` for a name that is not there; any other refusal is a failure.

use std::ffi::OsString;

use fs_core_contract::names::ParticipantName;
use fs_core_os::{OsNode, PrivateFolder, Refusal, RefusedReason};
use fs_core_value::CheckedName as _;

use crate::epochs::{EpochStore, StoreFailure};

/// The bytes of an epoch file: the part refuses empty files, the content carries nothing (the name is the value).
const MARK: &[u8] = b"1";

/// The epoch store of the door over the key-file part of a node and the private folder of the door.
pub struct KeyFileEpochs<'a> {
    node: &'a dyn OsNode,
    folder: &'a PrivateFolder,
}

impl<'a> KeyFileEpochs<'a> {
    /// The store in this private folder, through the key-file part of this node.
    #[must_use]
    pub fn new(node: &'a dyn OsNode, folder: &'a PrivateFolder) -> Self {
        Self { node, folder }
    }

    fn name(seat: &ParticipantName, epoch: u64) -> OsString {
        OsString::from(format!("epoch.{}.{epoch}", seat.as_str()))
    }

    /// Whether epoch `n` of the seat exists: `Gone` is "no", any other refusal is a failure.
    fn exists(&self, seat: &ParticipantName, epoch: u64) -> Result<bool, StoreFailure> {
        match self
            .node
            .key_file()
            .read_key(self.folder, &Self::name(seat, epoch))
        {
            Ok(_) => Ok(true),
            Err(Refusal::Refused(RefusedReason::Gone)) => Ok(false),
            Err(_) => Err(StoreFailure),
        }
    }
}

impl EpochStore for KeyFileEpochs<'_> {
    fn read(&self, seat: &ParticipantName) -> Result<u64, StoreFailure> {
        // epoch 0 is "no file": the run of files is 1..=top
        if !self.exists(seat, 1)? {
            return Ok(0);
        }
        // exponential search for a number that does not exist, then binary search for the end of the run
        let mut low = 1_u64;
        let mut high = 2_u64;
        while self.exists(seat, high)? {
            low = high;
            high = high.checked_mul(2).ok_or(StoreFailure)?;
        }
        while high - low > 1 {
            let middle = low + (high - low) / 2;
            if self.exists(seat, middle)? {
                low = middle;
            } else {
                high = middle;
            }
        }
        Ok(low)
    }

    /// Creates the file of the NEXT epoch: only `current + 1` is accepted (the run stays whole, a lower or a skipped number is
    /// refused), and the file is created, never overwritten, so a second writer of the same number fails.
    fn write(&self, seat: &ParticipantName, epoch: u64) -> Result<(), StoreFailure> {
        if epoch != self.read(seat)?.checked_add(1).ok_or(StoreFailure)? {
            return Err(StoreFailure);
        }
        self.node
            .key_file()
            .write_key(self.folder, &Self::name(seat, epoch), MARK)
            .map_err(|_| StoreFailure)
    }
}
