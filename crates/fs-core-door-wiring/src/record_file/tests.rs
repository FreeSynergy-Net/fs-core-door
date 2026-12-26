//! Rows of the seat record file: strict, whole-file refusal, no default seat.
//!
//! Pattern: Test rows.

use std::fmt::Write as _;

use super::{MAX_RECORDS, RecordFile};
use crate::{ImageId, SeatRecords as _};
use fs_core_contract::Acting;

const PERSON: &str = "urn:uuid:00000000-0000-4000-8000-000000000001";
const AI: &str = "urn:uuid:00000000-0000-4000-8000-000000000002";

fn image(path: &str) -> ImageId {
    ImageId {
        path: path.to_owned(),
        device: 7,
        inode: 9,
    }
}

fn good() -> String {
    format!(
        "# the records of the installation\n\
         record person 1000 /usr/bin/fs-starter {PERSON} - - - - yes\n\
         record ai 1000 /usr/bin/fs-agent {AI} claude-reader - {PERSON} fs-workflow no\n\
         record machine 0 /usr/libexec/fs-host urn:uuid:00000000-0000-4000-8000-000000000003 fs-workflow - {PERSON} - no\n"
    )
}

fn refused_line(text: &str) -> usize {
    RecordFile::parse(text).expect_err("must be refused").line
}

#[test]
fn a_good_file_gives_the_record_of_the_program_of_the_user_and_nothing_else() {
    let file = RecordFile::parse(&good()).unwrap();
    assert_eq!(file.len(), 3);
    let starter = file
        .record_of(1000, &image("/usr/bin/fs-starter"))
        .unwrap()
        .unwrap();
    assert_eq!(starter.acting, Acting::Person);
    assert!(starter.principal.is_none());
    assert!(
        file.takes_person_input(&image("/usr/bin/fs-starter"))
            .unwrap()
    );
    let agent = file
        .record_of(1000, &image("/usr/bin/fs-agent"))
        .unwrap()
        .unwrap();
    assert_eq!(agent.acting, Acting::Ai);
    assert_eq!(agent.audiences.len(), 1);
    assert!(
        !file
            .takes_person_input(&image("/usr/bin/fs-agent"))
            .unwrap()
    );
    // another user, or another program: no record, never a default
    assert!(
        file.record_of(1001, &image("/usr/bin/fs-starter"))
            .unwrap()
            .is_none()
    );
    assert!(
        file.record_of(1000, &image("/usr/bin/other"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn the_rules_of_a_principal_hold_in_the_file() {
    assert_eq!(
        refused_line(&format!(
            "record person 1000 /usr/bin/a {PERSON} - - {PERSON} - yes\n"
        )),
        1,
        "a person has no principal"
    );
    assert_eq!(
        refused_line(&format!("record ai 1000 /usr/bin/a {AI} s - - - no\n")),
        1,
        "an ai without a principal"
    );
    assert_eq!(
        refused_line(&format!(
            "record machine 0 /usr/bin/a {AI} s - {PERSON} - yes\n"
        )),
        1,
        "only a person seat may take a person's input"
    );
}

#[test]
fn a_run_an_unknown_acting_a_bad_path_and_a_double_row_refuse_the_whole_file() {
    let run = format!("record run 1000 /usr/bin/a {AI} - - {PERSON} - no\n");
    assert_eq!(refused_line(&run), 1);
    let dots = format!("record ai 1000 /usr/../bin/a {AI} s - {PERSON} - no\n");
    assert_eq!(refused_line(&dots), 1);
    let relative = format!("record ai 1000 bin/a {AI} s - {PERSON} - no\n");
    assert_eq!(refused_line(&relative), 1);
    let twice = format!(
        "{}{}",
        good(),
        "record person 1000 /usr/bin/fs-starter urn:uuid:00000000-0000-4000-8000-000000000009 - - - - yes\n"
    );
    assert_eq!(refused_line(&twice), 5);
    assert_eq!(refused_line("record ai 1000\n"), 1);
    assert_eq!(refused_line("seat x\n"), 1);
}

#[test]
fn a_file_with_more_records_than_the_bound_is_refused() {
    let mut text = String::new();
    for n in 0..=MAX_RECORDS {
        let _ = writeln!(
            text,
            "record ai 1000 /usr/bin/p{n} {AI} s{n} - {PERSON} - no"
        );
    }
    assert_eq!(refused_line(&text), MAX_RECORDS + 1);
}

#[test]
fn a_file_outside_the_system_data_is_refused_whole() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let error = RecordFile::load_system(&dir).expect_err("not a trusted path");
    assert_eq!(error.line, 0);
}
