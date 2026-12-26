//! The registered AI seats, read from one root-owned file.
//!
//! Pattern: Repository (read-only) over a strict text file, read through the trusted-path part (the whole way and the file judged
//! by handle, no link followed, read once from the judged handle, bounded). WRITING the file is registering, widening or re-vouching
//! a seat: human-only words with the door's one-shot confirmation, not here. A file that does not parse is refused as a whole, and
//! the door then knows NO AI seat (fail closed).
//!
//! The format, one row per line, words split by one space (`#` lines and blank lines are skipped):
//! `seat <name> <uid> <image-path> <voucher> <word>,<word>,...`
//! where `<name>` is the seat name, `<uid>` the user the program runs as, `<image-path>` the canonical path of the installed program
//! (no space), `<voucher>` the IRI of the person who answers for the seat, and the last word the command keys of the profile.

use std::io::Read;
use std::path::{Path, PathBuf};

use fs_core_contract::names::ParticipantName;
use fs_core_os::{PathFloor, PathTarget};
use fs_core_value::{CheckedName as _, PartyKind, PersonRef, Reference};

use crate::seats::{AiSeat, AiSeats, SeatsFailure};

/// The longest seat file, in bytes.
pub const MAX_SEAT_FILE: u64 = 256 * 1024;
/// The most seats one file may hold.
pub const MAX_SEATS: usize = 1024;

/// The seat file was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatFileRefused {
    /// The 1-based line, `0` when the file as a whole was refused (not found, not trusted, unreadable, too long).
    pub line: usize,
    /// What is wrong.
    pub reason: &'static str,
}

/// The AI seats of one parsed file.
#[derive(Clone, Debug, Default)]
pub struct SeatFile {
    seats: Vec<AiSeat>,
}

impl SeatFile {
    /// Reads the file of the installation: owned by root, on a way only root owns below `fs_core_os::SYSTEM_DATA` (the single anchor).
    ///
    /// # Errors
    /// [`SeatFileRefused`].
    pub fn load_system(path: &Path) -> Result<Self, SeatFileRefused> {
        Self::load(
            path,
            &PathFloor::System {
                anchors: vec![PathBuf::from(fs_core_os::SYSTEM_DATA)],
            },
        )
    }

    /// Reads the file: judged by the trusted-path part of this build's node, read once from the judged handle, bounded.
    pub(crate) fn load(path: &Path, floor: &PathFloor) -> Result<Self, SeatFileRefused> {
        let whole = |reason| SeatFileRefused { line: 0, reason };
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
        file.take(MAX_SEAT_FILE + 1)
            .read_to_string(&mut text)
            .map_err(|_| whole("the file does not read"))?;
        if u64::try_from(text.len()).unwrap_or(u64::MAX) > MAX_SEAT_FILE {
            return Err(whole("the file is too long"));
        }
        Self::parse(&text)
    }

    /// Reads the rows strictly.
    pub(crate) fn parse(text: &str) -> Result<Self, SeatFileRefused> {
        let mut seats: Vec<AiSeat> = Vec::new();
        for (index, line) in text.lines().enumerate() {
            let bad = |reason| SeatFileRefused {
                line: index + 1,
                reason,
            };
            let line = line.trim_end();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<&str> = line.split(' ').collect();
            let ["seat", name, uid, image, voucher, words] = parts.as_slice() else {
                return Err(bad("an unknown kind of row or a wrong number of words"));
            };
            let name =
                ParticipantName::parse(name).map_err(|_| bad("the seat name is not a name"))?;
            let uid: u32 = uid
                .parse()
                .map_err(|_| bad("the user id is not a number"))?;
            if !image.starts_with('/')
                || image.contains("..")
                || image.bytes().any(|b| b.is_ascii_control())
            {
                return Err(bad("the program path is not an absolute canonical path"));
            }
            let voucher =
                Reference::parse(voucher).map_err(|_| bad("the voucher is not a reference"))?;
            let words: Vec<String> = words.split(',').map(str::to_owned).collect();
            if words.iter().any(|w| !word_ok(w)) {
                return Err(bad(
                    "a granted word is empty or has a character outside a-z 0-9 . - _",
                ));
            }
            if seats.len() >= MAX_SEATS {
                return Err(bad("more seats than the file may hold"));
            }
            if seats.iter().any(|s| s.uid == uid && s.name == name) {
                return Err(bad("the seat of this user is defined twice"));
            }
            seats.push(AiSeat {
                name,
                uid,
                image_path: (*image).to_owned(),
                voucher: PersonRef {
                    id: voucher,
                    kind: PartyKind::Person,
                    frozen_copy: None,
                },
                words,
            });
        }
        Ok(Self { seats })
    }

    /// How many seats the file holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.seats.len()
    }

    /// Whether the file holds no seat.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.seats.is_empty()
    }
}

fn word_ok(word: &str) -> bool {
    !word.is_empty()
        && word.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        })
}

impl AiSeats for SeatFile {
    fn seat(&self, uid: u32, name: &ParticipantName) -> Result<Option<AiSeat>, SeatsFailure> {
        Ok(self
            .seats
            .iter()
            .find(|s| s.uid == uid && &s.name == name)
            .cloned())
    }

    fn vouched_by(&self, voucher: &PersonRef) -> Result<Vec<ParticipantName>, SeatsFailure> {
        Ok(self
            .seats
            .iter()
            .filter(|s| &s.voucher == voucher)
            .map(|s| s.name.clone())
            .collect())
    }
}
