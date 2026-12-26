//! Pattern: Test rows (the seat file: strict reading and the judged read of a real file).

#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use fs_core_contract::names::ParticipantName;
#[cfg(unix)]
use fs_core_os::PathFloor;

use crate::{AiSeats, SeatFile};

const GOOD: &str = "# seats\nseat claude-strategy 1000 /usr/bin/fs-starter urn:uuid:00000000-0000-4000-8000-000000000001 workflow.list,workflow.run\n\nseat claude-reader 1000 /usr/bin/fs-starter urn:uuid:00000000-0000-4000-8000-000000000001 workflow.list\n";

fn name(text: &str) -> ParticipantName {
    ParticipantName::from_spelling(text).unwrap()
}

#[test]
fn a_good_file_gives_the_seats_by_user_and_by_voucher() {
    let file = SeatFile::parse(GOOD).unwrap();
    assert_eq!(file.len(), 2);
    let strategy = file.seat(1000, &name("claude-strategy")).unwrap().unwrap();
    assert_eq!(strategy.image_path, "/usr/bin/fs-starter");
    assert_eq!(strategy.words, ["workflow.list", "workflow.run"]);
    assert!(
        file.seat(1001, &name("claude-strategy")).unwrap().is_none(),
        "another user"
    );
    assert!(file.seat(1000, &name("unknown")).unwrap().is_none());
    assert_eq!(file.vouched_by(&strategy.voucher).unwrap().len(), 2);
    assert!(SeatFile::parse("# nothing\n").unwrap().is_empty());
}

#[test]
fn the_reading_is_strict_and_a_bad_row_refuses_the_whole_file() {
    let reason = |text: &str| SeatFile::parse(text).unwrap_err();
    let row = |image: &str, voucher: &str, words: &str, name: &str, uid: &str| {
        format!("seat {name} {uid} {image} {voucher} {words}")
    };
    let v = "urn:uuid:00000000-0000-4000-8000-000000000001";
    assert_eq!(reason("flavour a b").line, 1);
    assert_eq!(
        reason("seat only three words").reason,
        "an unknown kind of row or a wrong number of words"
    );
    assert_eq!(
        reason(&row("/usr/bin/x", v, "w.list", "Bad Name", "1")).line,
        1
    );
    assert_eq!(
        reason(&row("/usr/bin/x", v, "w.list", "claude", "root")).reason,
        "the user id is not a number"
    );
    assert_eq!(
        reason(&row("usr/bin/x", v, "w.list", "claude", "1")).reason,
        "the program path is not an absolute canonical path"
    );
    assert_eq!(
        reason(&row("/usr/../bin/x", v, "w.list", "claude", "1")).reason,
        "the program path is not an absolute canonical path"
    );
    assert_eq!(
        reason(&row(
            "/usr/bin/x",
            "not a reference",
            "w.list",
            "claude",
            "1"
        ))
        .line,
        1
    );
    assert_eq!(
        reason(&row("/usr/bin/x", v, "w.list,", "claude", "1")).reason,
        "a granted word is empty or has a character outside a-z 0-9 . - _"
    );
    assert_eq!(
        reason(&row("/usr/bin/x", v, "W.LIST", "claude", "1")).line,
        1
    );
    let twice = format!(
        "{}\n{}",
        row("/usr/bin/x", v, "w.list", "claude", "1"),
        row("/usr/bin/y", v, "w.list", "claude", "1")
    );
    assert_eq!(reason(&twice).line, 2);
    // the same name for another user is a different seat
    assert!(
        SeatFile::parse(&format!(
            "{}\n{}",
            row("/usr/bin/x", v, "w.list", "claude", "1"),
            row("/usr/bin/x", v, "w.list", "claude", "2")
        ))
        .is_ok()
    );
}

#[cfg(unix)]
#[test]
fn the_file_is_judged_by_handle_and_a_loose_or_linked_file_is_refused() {
    let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.path().join("ai-seats");
    fs::write(&path, GOOD).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let read = SeatFile::load(&path, &PathFloor::Person).unwrap();
    assert_eq!(read.len(), 2);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
    assert!(
        SeatFile::load(&path, &PathFloor::Person).is_err(),
        "writable by others"
    );
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(SeatFile::load(&link, &PathFloor::Person).is_err(), "a link");
    assert!(
        SeatFile::load(&dir.path().join("none"), &PathFloor::Person).is_err(),
        "missing"
    );
    // too long
    fs::write(
        &path,
        "#".repeat(usize::try_from(crate::MAX_SEAT_FILE).unwrap() + 1),
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        SeatFile::load(&path, &PathFloor::Person)
            .unwrap_err()
            .reason,
        "the file is too long"
    );
}
