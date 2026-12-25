//! Rows of the door key file: made once, read back strictly, never printed.

#![cfg(unix)]

mod support;

use std::os::unix::fs::PermissionsExt;

use fs_core_door_service::{DoorKey, KeyError};
use support::private_dir;

#[test]
fn the_key_is_made_once_with_mode_0600_and_read_back_equal() {
    let dir = private_dir();
    let made = DoorKey::create(dir.path()).unwrap();
    let file = dir.path().join("door.key");
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(std::fs::metadata(&file).unwrap().len(), 32);
    assert_eq!(DoorKey::load(dir.path()).unwrap().public(), made.public());
    assert_eq!(DoorKey::create(dir.path()).unwrap_err(), KeyError::Exists);
    assert_eq!(
        DoorKey::load(dir.path()).unwrap().public(),
        made.public(),
        "a refused create changes nothing"
    );
}

#[test]
fn a_key_file_that_is_not_exactly_ours_is_refused() {
    let dir = private_dir();
    let file = dir.path().join("door.key");
    DoorKey::create(dir.path()).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    assert_eq!(DoorKey::load(dir.path()).unwrap_err(), KeyError::Unsafe);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&file, [0_u8; 31]).unwrap();
    assert_eq!(DoorKey::load(dir.path()).unwrap_err(), KeyError::Unsafe);
}

#[test]
fn a_link_in_place_of_the_key_is_never_followed() {
    let dir = private_dir();
    let elsewhere = private_dir();
    DoorKey::create(elsewhere.path()).unwrap();
    std::os::unix::fs::symlink(
        elsewhere.path().join("door.key"),
        dir.path().join("door.key"),
    )
    .unwrap();
    assert_eq!(DoorKey::load(dir.path()).unwrap_err(), KeyError::Missing);
}

#[test]
fn a_missing_key_and_a_folder_that_is_not_private_are_refused() {
    let dir = private_dir();
    assert_eq!(DoorKey::load(dir.path()).unwrap_err(), KeyError::Missing);
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(DoorKey::create(dir.path()).unwrap_err(), KeyError::Folder);
    assert_eq!(DoorKey::load(dir.path()).unwrap_err(), KeyError::Folder);
}

#[test]
fn the_key_prints_nothing() {
    let dir = private_dir();
    assert_eq!(
        format!("{:?}", DoorKey::create(dir.path()).unwrap()),
        "DoorKey(..)"
    );
}

#[test]
fn the_rule_of_an_opened_key_file_names_every_condition() {
    use fs_core_door_service::is_ours;
    assert!(is_ours(true, 1000, 1000, 0o100_600, 32));
    assert!(
        !is_ours(false, 1000, 1000, 0o100_600, 32),
        "no regular file"
    );
    assert!(!is_ours(true, 0, 1000, 0o100_600, 32), "another owner");
    assert!(!is_ours(true, 1000, 1000, 0o100_640, 32), "group readable");
    assert!(
        !is_ours(true, 1000, 1000, 0o100_400, 32),
        "not exactly 0600"
    );
    assert!(!is_ours(true, 1000, 1000, 0o100_600, 33), "wrong size");
}
