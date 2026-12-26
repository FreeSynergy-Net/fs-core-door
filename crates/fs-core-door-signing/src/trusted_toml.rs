//! The ONE reader of the root-owned TOML files of the door (the seat file, the seat record file, the signed plan).
//!
//! Pattern: Facade over the foreign `toml` crate (used unchanged, no default features) with a Chain of fail-closed checks: the file is
//! judged by the trusted-path part (the whole way and the file by handle, no link followed), read ONCE from the judged handle under a
//! size bound, must start with its `format` key (the first key of every such file: `format = "fs-seats/1"`), and is read into a TYPED
//! struct of the caller. The caller's struct must say `#[serde(deny_unknown_fields)]` and must not use `flatten` or untagged enums
//! (both switch the strictness off silently). A file that does not read is refused AS A WHOLE; nothing here has a default.

use std::io::Read as _;
use std::path::Path;

use fs_core_os::{PathFloor, PathTarget};
use serde::de::DeserializeOwned;

/// The file was refused. The reason is for the audit and the log; it carries no value of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TomlRefused {
    /// What is wrong, in plain words.
    pub reason: &'static str,
}

const fn refuse(reason: &'static str) -> TomlRefused {
    TomlRefused { reason }
}

/// Reads `path` into `T` after the checks named in the module text.
///
/// `format` is the value the first key `format` must have; `max_bytes` bounds the file (the read stops one byte past it).
///
/// # Errors
/// [`TomlRefused`]: the path is not trusted or not readable, the file is longer than the bound, is not text, does not start with its
/// `format` key, names another format, or does not fit `T` (an unknown field, a missing field, a wrong type, a duplicate key).
pub fn read_trusted_toml<T: DeserializeOwned>(
    path: &Path,
    floor: &PathFloor,
    format: &str,
    max_bytes: u64,
) -> Result<T, TomlRefused> {
    let node = fs_core_os::this_node();
    let judged = node
        .trusted_path()
        .judge(path, floor, PathTarget::File)
        .map_err(|_| refuse("the file is missing or not on a trusted path"))?;
    let file = node
        .file_handle()
        .reopen_for_read(&judged)
        .map_err(|_| refuse("the file cannot be opened"))?;
    let mut text = String::new();
    file.take(max_bytes + 1)
        .read_to_string(&mut text)
        .map_err(|_| refuse("the file does not read as text"))?;
    if u64::try_from(text.len()).unwrap_or(u64::MAX) > max_bytes {
        return Err(refuse("the file is too long"));
    }
    parse_toml(&text, format)
}

/// The same checks on text already read (the signed plan hands over the bytes that were verified).
///
/// # Errors
/// [`TomlRefused`], as [`read_trusted_toml`].
pub fn parse_toml<T: DeserializeOwned>(text: &str, format: &str) -> Result<T, TomlRefused> {
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'));
    let expected = format!("format = \"{format}\"");
    if first != Some(expected.as_str()) {
        return Err(refuse(
            "the first key of the file is not `format` with the expected value",
        ));
    }
    toml::from_str(text).map_err(|_| refuse("the file does not fit its format"))
}
