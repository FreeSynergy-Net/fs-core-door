//! Rows of the real decider of the door: the audience the seat record allows, the guard chain under a deadline of its own, the first
//! start from the compiled floor alone, and every failure declining.

#![cfg(unix)]

mod support;

use std::time::Duration;

use fs_core_contract::{Acting, ActorId};
use fs_core_door_guard::{GroupName, PositiveRef};
use fs_core_door_service::Declined;
use fs_core_door_wiring_kit::{InMemoryRecords, InMemoryRights, TestRegistry};
use fs_core_value::CheckedName as _;
use support::{decide, decider, image, person, plain, records, request, with_guard};

#[test]
fn the_first_start_with_an_empty_registry_mints_for_a_person_from_the_floor_alone() {
    let ask = request(Acting::Person, "person:a", "host-x");
    assert_eq!(decide(&plain(), &ask, Acting::Person), Ok(()));
}

#[test]
fn an_audience_the_record_does_not_name_a_missing_record_and_an_unmeasured_peer_decline_before_the_guard()
 {
    let ask = request(Acting::Person, "person:a", "host-y");
    assert_eq!(
        decide(&plain(), &ask, Acting::Person),
        Err(Declined("audience-not-allowed"))
    );
    let no_record = decider(
        TestRegistry::default(),
        InMemoryRights::default(),
        InMemoryRecords::default(),
        Some(image()),
        Duration::from_secs(2),
    );
    let ask = request(Acting::Person, "person:a", "host-x");
    assert_eq!(
        decide(&no_record, &ask, Acting::Person),
        Err(Declined("no-record"))
    );
    let unmeasured = decider(
        TestRegistry::default(),
        InMemoryRights::default(),
        records(&["host-x"]),
        None,
        Duration::from_secs(2),
    );
    assert_eq!(
        decide(&unmeasured, &ask, Acting::Person),
        Err(Declined("peer-unmeasured"))
    );
    let mut broken = records(&["host-x"]);
    broken.broken = true;
    let unreadable = decider(
        TestRegistry::default(),
        InMemoryRights::default(),
        broken,
        Some(image()),
        Duration::from_secs(2),
    );
    assert_eq!(
        decide(&unreadable, &ask, Acting::Person),
        Err(Declined("records-unreadable"))
    );
}

#[test]
fn an_unreadable_rights_source_and_a_source_that_hangs_decline() {
    let group = GroupName::parse("staff").unwrap();
    let guard = with_guard(PositiveRef::MemberOf(group));
    let ask = request(Acting::Person, "person:a", "host-x");
    let unreadable = decider(
        guard.clone(),
        InMemoryRights {
            unreadable: true,
            ..InMemoryRights::default()
        },
        records(&["host-x"]),
        Some(image()),
        Duration::from_secs(2),
    );
    assert_eq!(
        decide(&unreadable, &ask, Acting::Person),
        Err(Declined("chain-refused"))
    );
    let hanging = decider(
        guard,
        InMemoryRights {
            delay: Some(Duration::from_millis(600)),
            ..InMemoryRights::default()
        },
        records(&["host-x"]),
        Some(image()),
        Duration::from_millis(50),
    );
    assert_eq!(
        decide(&hanging, &ask, Acting::Person),
        Err(Declined("chain-timeout"))
    );
}

#[test]
fn no_default_right_a_member_guard_refuses_whoever_the_source_does_not_list() {
    let group = GroupName::parse("staff").unwrap();
    let ask = request(Acting::Person, "person:a", "host-x");
    let nobody = decider(
        with_guard(PositiveRef::MemberOf(group.clone())),
        InMemoryRights::default(),
        records(&["host-x"]),
        Some(image()),
        Duration::from_secs(2),
    );
    assert_eq!(
        decide(&nobody, &ask, Acting::Person),
        Err(Declined("chain-refused"))
    );
    let listed = decider(
        with_guard(PositiveRef::MemberOf(group)),
        InMemoryRights {
            members: vec![ActorId::Person(person("person:a"))],
            ..InMemoryRights::default()
        },
        records(&["host-x"]),
        Some(image()),
        Duration::from_secs(2),
    );
    assert_eq!(decide(&listed, &ask, Acting::Person), Ok(()));
}
