//! The private door key in an owner-only file.
//!
//! Pattern: Guard (the file is opened once without following a link and every question is asked of that open handle). Layout: exactly the
//! 32 bytes of the Ed25519 seed, mode 0600, owned by this user, in a folder that passes the private-folder check.

use std::fmt;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::Path;

use ed25519_dalek::{SigningKey, VerifyingKey};
use fs_core_os::check_private_dir;
use zeroize::Zeroizing;

const FILE: &str = "door.key";

/// Why the key was not made or read.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyError {
    /// The folder is not a private folder of this user.
    Folder,
    /// A key exists already (never replaced by `create`).
    Exists,
    /// There is no key file, or it cannot be opened (a link is never followed).
    Missing,
    /// The file is no regular file of this user with mode 0600 and exactly 32 bytes.
    Unsafe,
    /// The system gave no random bytes, or a write failed.
    Io,
}

/// The facts of an opened key file against the rule: a regular file, owned by this user, mode exactly 0600, exactly 32 bytes.
#[must_use]
pub const fn is_ours(regular: bool, owner: u32, me: u32, mode: u32, len: u64) -> bool {
    regular && owner == me && mode & 0o777 == 0o600 && len == 32
}

/// The private key of the door. It prints nothing and is zeroed when dropped.
pub struct DoorKey(SigningKey);

impl fmt::Debug for DoorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DoorKey(..)")
    }
}

impl DoorKey {
    /// Makes the key once. It never replaces a key that exists.
    ///
    /// # Errors
    /// [`KeyError`].
    pub fn create(dir: &Path) -> Result<Self, KeyError> {
        check_private_dir(dir).map_err(|_| KeyError::Folder)?;
        let mut seed = Zeroizing::new([0_u8; 32]);
        rustix::rand::getrandom(&mut seed[..], rustix::rand::GetRandomFlags::empty())
            .map_err(|_| KeyError::Io)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(i32::try_from(rustix::fs::OFlags::NOFOLLOW.bits()).unwrap_or(0))
            .open(dir.join(FILE))
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    KeyError::Exists
                } else {
                    KeyError::Io
                }
            })?;
        file.write_all(&seed[..])
            .and_then(|()| file.sync_all())
            .map_err(|_| KeyError::Io)?;
        Ok(Self(SigningKey::from_bytes(&seed)))
    }

    /// Reads the key back, strictly.
    ///
    /// # Errors
    /// [`KeyError`].
    pub fn load(dir: &Path) -> Result<Self, KeyError> {
        check_private_dir(dir).map_err(|_| KeyError::Folder)?;
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(i32::try_from(rustix::fs::OFlags::NOFOLLOW.bits()).unwrap_or(0))
            .open(dir.join(FILE))
            .map_err(|_| KeyError::Missing)?;
        let meta = file.metadata().map_err(|_| KeyError::Io)?;
        if !is_ours(
            meta.is_file(),
            meta.uid(),
            rustix::process::geteuid().as_raw(),
            meta.mode(),
            meta.len(),
        ) {
            return Err(KeyError::Unsafe);
        }
        let mut seed = Zeroizing::new([0_u8; 32]);
        file.read_exact(&mut seed[..]).map_err(|_| KeyError::Io)?;
        Ok(Self(SigningKey::from_bytes(&seed)))
    }

    /// The public key, for the clients.
    #[must_use]
    pub fn public(&self) -> VerifyingKey {
        self.0.verifying_key()
    }

    pub(crate) const fn signing(&self) -> &SigningKey {
        &self.0
    }
}
