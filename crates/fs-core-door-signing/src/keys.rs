//! `TrustedKeys`: the pinned keys of the installation, read from one root-owned, read-only file.
//!
//! Pattern: Value object over a strict parser. The file is the whole trust: a fingerprint, a role, a validity window and the public
//! key of each entry, the revoked fingerprints (they win), and the latest time seen (a clock that is behind it refuses).
//!
//! The file is lines: `fs-signing-keys/1`, `latest-seen <ms>`, `key <role> <fingerprint> <not-before-ms> <not-after-ms or -> <key hex>`
//! and `revoked <fingerprint>`. Fingerprints are lower-case hex. A line that is none of these, a double entry or a file over the
//! bound is refused as a whole.

#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io::Read;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
use rustix::fs::{Mode, OFlags};

use fs_core_time::Utc;

use crate::{Reason, Refused, Role};

/// The largest key file read, in bytes.
pub const MAX_KEY_FILE: u64 = 256 * 1024;
/// The most lines of a key file.
pub const MAX_LINES: usize = 256;
/// The largest public key of one entry, in bytes.
pub const MAX_KEY_BYTES: usize = 16 * 1024;

const HEADER: &str = "fs-signing-keys/1";

/// One pinned key.
#[derive(Clone, Debug)]
pub struct Entry {
    pub(crate) role: Role,
    pub(crate) fingerprint: String,
    pub(crate) not_before: i64,
    pub(crate) not_after: Option<i64>,
    pub(crate) key: Vec<u8>,
}

/// The pinned keys, the revoked fingerprints and the latest time seen.
#[derive(Clone, Debug, Default)]
pub struct TrustedKeys {
    pub(crate) entries: Vec<Entry>,
    pub(crate) revoked: Vec<String>,
    pub(crate) latest_seen: i64,
}

fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || text.is_empty() {
        return None;
    }
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let high = char::from(pair[0]).to_digit(16)?;
            let low = char::from(pair[1]).to_digit(16)?;
            u8::try_from(high * 16 + low).ok()
        })
        .collect()
}

fn fingerprint(text: &str) -> Option<String> {
    // 40 hex digits (a version 4 key) or 64 (a version 6 key)
    let clean = (text.len() == 40 || text.len() == 64)
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    clean.then(|| text.to_owned())
}

impl TrustedKeys {
    /// No keys: everything is refused.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Reads the text of a key file, strictly. Crate-private: the only public way to trust keys is [`TrustedKeys::load_system`].
    ///
    /// # Errors
    /// [`Refused`] (reason `KeyFile`) for anything that is not exactly the format.
    pub(crate) fn parse(text: &str) -> Result<Self, Refused> {
        let bad = || Refused::because(Reason::KeyFile);
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(bad());
        }
        let mut keys = Self::default();
        let mut seen_latest = false;
        for (count, line) in lines.enumerate() {
            if count >= MAX_LINES {
                return Err(bad());
            }
            let parts: Vec<&str> = line.split(' ').collect();
            match parts.as_slice() {
                ["latest-seen", ms] if !seen_latest => {
                    keys.latest_seen = ms.parse().map_err(|_| bad())?;
                    seen_latest = true;
                }
                ["revoked", print] => {
                    keys.revoked.push(fingerprint(print).ok_or_else(bad)?);
                }
                ["key", role, print, before, after, key] => {
                    let print = fingerprint(print).ok_or_else(bad)?;
                    if keys.entries.iter().any(|e| e.fingerprint == print) {
                        return Err(bad());
                    }
                    let key = hex(key)
                        .filter(|k| k.len() <= MAX_KEY_BYTES)
                        .ok_or_else(bad)?;
                    keys.entries.push(Entry {
                        role: Role::parse(role).ok_or_else(bad)?,
                        fingerprint: print,
                        not_before: before.parse().map_err(|_| bad())?,
                        not_after: match *after {
                            "-" => None,
                            ms => Some(ms.parse().map_err(|_| bad())?),
                        },
                        key,
                    });
                }
                _ => return Err(bad()),
            }
        }
        Ok(keys)
    }

    /// Reads the key file at `path`: the folder and the file must pass `check_trusted_path`, the file must be owned by `owner` (the
    /// system owner is 0; the rows of this crate pass their own user) and not writable by group or others, and it is read once from the open
    /// handle up to [`MAX_KEY_FILE`].
    ///
    /// # Errors
    /// [`Refused`]: `NoKeys` when the file is missing, not on a trusted path, not owned by `owner` or writable; `KeyFile` when it does
    /// not read.
    #[cfg(unix)]
    pub(crate) fn load(path: &Path, owner: u32) -> Result<Self, Refused> {
        let none = || Refused::because(Reason::NoKeys);
        fs_core_os::check_trusted_path(path.parent().ok_or_else(none)?).map_err(|_| none())?;
        // A link is refused: the file is opened with the link not followed.
        let file = File::from(
            rustix::fs::open(
                path,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|_| none())?,
        );
        let meta = file.metadata().map_err(|_| none())?;
        if !meta.is_file() || meta.uid() != owner || meta.mode() & 0o022 != 0 {
            return Err(none());
        }
        let mut text = String::new();
        file.take(MAX_KEY_FILE + 1)
            .read_to_string(&mut text)
            .map_err(|_| Refused::because(Reason::KeyFile))?;
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_KEY_FILE {
            return Err(Refused::because(Reason::KeyFile));
        }
        Self::parse(&text)
    }

    /// The key file of the installation: owned by root (0). This is the ONLY public way to get trusted keys: no caller can build trust
    /// from a text or from a file of its own user.
    ///
    /// # Errors
    /// As [`TrustedKeys::load`].
    #[cfg(unix)]
    pub fn load_system(path: &Path) -> Result<Self, Refused> {
        Self::load(path, 0)
    }

    /// Whether the clock may be believed: not behind the latest time the file has seen.
    #[must_use]
    pub fn clock_ok(&self, now: Utc) -> bool {
        now.millis() >= self.latest_seen
    }
}
