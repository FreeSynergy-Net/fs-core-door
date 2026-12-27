//! Rows of the miniature door: a stamp of a person made by the real minter is accepted by the real client, a changed byte is refused.

use fs_core_door_wiring_kit::TestDoor;

fn private() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(
        dir.path(),
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    dir
}

#[test]
fn the_real_client_accepts_the_stamp_of_the_real_minter() {
    let dir = private();
    let door = TestDoor::new(dir.path(), "host-x").unwrap();
    let stamp = door.stamp_for("person:a").unwrap();
    let verified = door
        .client()
        .verify(&TestDoor::facts(), Some(&stamp))
        .unwrap();
    assert_eq!(verified.stamp().caller().canonical(), "person:a");
}

#[test]
fn a_changed_byte_is_refused_by_the_real_client() {
    let dir = private();
    let door = TestDoor::new(dir.path(), "host-x").unwrap();
    let mut stamp = door.stamp_for("person:a").unwrap();
    *stamp.bytes.last_mut().unwrap() ^= 1;
    assert!(
        door.client()
            .verify(&TestDoor::facts(), Some(&stamp))
            .is_err()
    );
}
