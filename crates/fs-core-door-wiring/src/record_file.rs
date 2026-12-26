//! The real seat records: one root-owned text file, read through the trusted-path part.
//!
//! Pattern: Repository (read-only) over a strict text file; the whole way and the file are judged by handle (no link followed), the file
//! is read once from the judged handle under a size bound. WRITING the file grants a stamp identity: a human-only word of its own
//! with the door's one-shot confirmation, not here. A file that does not parse is refused as a whole and the door then knows NO seat
//! (fail closed).
//!
//! One row per line, words split by one space (`#` lines and blank lines are skipped):
//! `record <acting> <uid> <image-path> <caller> <seat|-> <home|-> <principal|-> <audiences|-> <person-input>`
//! where `<acting>` is `person`, `ai` or `machine` (a run is never a record), `<uid>` the user the program runs as, `<image-path>` the
//! canonical path of the installed program, `<caller>`, `<home>` and `<principal>` references (`-` for none), `<seat>` the seat name,
//! `<audiences>` the hosts it may ask a stamp for (comma separated, `-` for none) and `<person-input>` `yes` for a program that takes a
//! person's real input, otherwise `no`. A person has no principal; an AI or a machine has one.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use fs_core_contract::Acting;
use fs_core_contract::names::{HostName, ParticipantName};
use fs_core_os::{PathFloor, PathTarget};
use fs_core_value::{CheckedName as _, PartyKind, PersonRef, Reference};
use sha2::Digest as _;

use crate::{ImageId, RecordsError, SeatRecord, SeatRecords};

/// The longest record file, in bytes.
pub const MAX_RECORD_FILE: u64 = 256 * 1024;
/// The most records one file may hold.
pub const MAX_RECORDS: usize = 1024;

/// The record file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordFileRefused {
    /// The 1-based line, `0` when the file as a whole was refused (not found, not trusted, unreadable, too long).
    pub line: usize,
    /// What is wrong.
    pub reason: &'static str,
}

/// The seat records of one parsed file.
#[derive(Clone, Debug, Default)]
pub struct RecordFile {
    rows: Vec<(SeatRecord, bool)>,
    digest: [u8; 32],
}

impl RecordFile {
    /// Reads the file of the installation: owned by root, on a way only root owns below `fs_core_os::SYSTEM_DATA` (the single anchor).
    ///
    /// # Errors
    /// [`RecordFileRefused`].
    pub fn load_system(path: &Path) -> Result<Self, RecordFileRefused> {
        let floor = PathFloor::System {
            anchors: vec![PathBuf::from(fs_core_os::SYSTEM_DATA)],
        };
        Self::load(path, &floor)
    }

    pub(crate) fn load(path: &Path, floor: &PathFloor) -> Result<Self, RecordFileRefused> {
        let whole = |reason| RecordFileRefused { line: 0, reason };
        let node = fs_core_os::this_node();
        let judged = node
            .trusted_path()
            .judge(path, floor, PathTarget::File)
            .map_err(|_| whole("the file is missing or not on a trusted path"))?;
        let file = node
            .file_handle()
            .reopen_for_read(&judged)
            .map_err(|_| whole("the file cannot be opened"))?;
        let mut text = String::new();
        file.take(MAX_RECORD_FILE + 1)
            .read_to_string(&mut text)
            .map_err(|_| whole("the file does not read"))?;
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_RECORD_FILE {
            return Err(whole("the file is too long"));
        }
        Self::parse(&text)
    }

    /// Reads the rows strictly.
    pub(crate) fn parse(text: &str) -> Result<Self, RecordFileRefused> {
        let mut rows: Vec<(SeatRecord, bool)> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let bad = |reason| RecordFileRefused {
                line: index + 1,
                reason,
            };
            let line = line.trim_end();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let row = parse_row(line).map_err(bad)?;
            if rows.len() >= MAX_RECORDS {
                return Err(bad("more records than the file may hold"));
            }
            if rows
                .iter()
                .any(|(r, _)| r.uid == row.0.uid && r.image.path == row.0.image.path)
            {
                return Err(bad("this program of this user is defined twice"));
            }
            rows.push(row);
        }
        Ok(Self {
            rows,
            digest: sha2::Sha256::digest(text.as_bytes()).into(),
        })
    }

    /// The SHA-256 of the text this file was read from: two files with the same digest give the same records.
    #[must_use]
    pub const fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    /// How many records the file holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the file holds no record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// One row: the record and whether its program takes a person's real input.
fn parse_row(line: &str) -> Result<(SeatRecord, bool), &'static str> {
    let parts: Vec<&str> = line.split(' ').collect();
    let [
        "record",
        acting,
        uid,
        image,
        caller,
        seat,
        home,
        principal,
        audiences,
        input,
    ] = parts.as_slice()
    else {
        return Err("an unknown kind of row or a wrong number of words");
    };
    let acting = match *acting {
        "person" => Acting::Person,
        "ai" => Acting::Ai,
        "machine" => Acting::Machine,
        _ => return Err("the acting is not person, ai or machine"),
    };
    let uid: u32 = uid.parse().map_err(|_| "the user id is not a number")?;
    if !image.starts_with('/')
        || image.contains("..")
        || image.bytes().any(|b| b.is_ascii_control())
    {
        return Err("the program path is not an absolute canonical path");
    }
    let reference = |text: &str| Reference::parse(text).map_err(|_| "not a reference");
    let caller = reference(caller)?;
    let seat = optional(seat)
        .map(|name| ParticipantName::parse(name).map_err(|_| "the seat name is not a name"))
        .transpose()?;
    let home = optional(home).map(reference).transpose()?;
    let principal = optional(principal)
        .map(|text| {
            reference(text).map(|id| PersonRef {
                id,
                kind: PartyKind::Person,
                frozen_copy: None,
            })
        })
        .transpose()?;
    if (acting == Acting::Person) != principal.is_none() {
        return Err("a person has no principal, an ai or a machine has one");
    }
    let audiences = match optional(audiences) {
        None => Vec::new(),
        Some(list) => list
            .split(',')
            .map(|name| HostName::parse(name).map_err(|_| "an audience is not a host name"))
            .collect::<Result<Vec<_>, _>>()?,
    };
    let takes_input = match *input {
        "yes" => true,
        "no" => false,
        _ => return Err("the person-input word is not yes or no"),
    };
    if takes_input && acting != Acting::Person {
        return Err("only a person seat may take a person's real input");
    }
    let record = SeatRecord {
        uid,
        image: ImageId {
            path: (*image).to_owned(),
            device: 0,
            inode: 0,
        },
        caller,
        acting,
        seat,
        home,
        principal,
        audiences,
    };
    Ok((record, takes_input))
}

/// `-` is "none".
fn optional(word: &str) -> Option<&str> {
    (word != "-").then_some(word)
}

impl SeatRecords for RecordFile {
    fn record_of(&self, uid: u32, image: &ImageId) -> Result<Option<SeatRecord>, RecordsError> {
        Ok(self
            .rows
            .iter()
            .find(|(r, _)| r.uid == uid && r.image == *image)
            .map(|(r, _)| SeatRecord {
                image: image.clone(),
                ..r.clone()
            }))
    }

    fn takes_person_input(&self, image: &ImageId) -> Result<bool, RecordsError> {
        Ok(self
            .rows
            .iter()
            .any(|(r, input)| *input && r.image == *image))
    }
}

#[cfg(test)]
mod tests;
