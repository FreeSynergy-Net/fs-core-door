//! Rows of the stamp of a RUN: its principal is the one of the PARENT stamp the door verifies with its own key, never a field the
//! host sends; a forged, ended or older-epoch parent gives no stamp; a run keeps one principal while its parent lives.

mod support;

use fs_core_contract::Acting;
use fs_core_door_client::{ConnectionFacts, DoorClient, Signed};
use fs_core_door_service::{Declined, DoorKey, MintError, MintRequest, Minter};
use fs_core_value::Reference;
use support::{Counter, Yes, ask, minter, peer, private_dir};

fn reference(text: &str) -> Reference {
    Reference::parse(text).unwrap()
}

fn parent_of(minter: &Minter, person: &str) -> Signed {
    let request = MintRequest {
        caller: reference(person),
        ..ask()
    };
    minter.mint(&request, &Yes).unwrap()
}

const RUN: &str = "urn:uuid:0192f5a0-7b1c-7cde-8f00-0000000000a1";

fn run_ask(run: &str) -> MintRequest {
    MintRequest {
        caller: reference(run),
        acting: Acting::Machine,
        principal: None,
        ..ask()
    }
}

fn declined(code: &'static str) -> MintError {
    MintError::Declined(Declined(code))
}

#[test]
fn a_run_stamp_has_the_principal_of_its_parent_and_acts_as_a_run() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let parent = parent_of(&minter, "person:a");
    let signed = minter.mint_run(&run_ask(RUN), &parent, &Yes).unwrap();
    let door = DoorClient::new(
        DoorKey::load(dir.path()).unwrap().public(),
        "host-x",
        counter,
    );
    let facts = ConnectionFacts {
        connection: run_ask(RUN).connection,
        peer: peer(),
    };
    let verified = door.verify(&facts, Some(&signed)).unwrap();
    assert_eq!(verified.stamp().acting(), Acting::Run);
    assert_eq!(*verified.stamp().caller(), reference(RUN));
    assert_eq!(*verified.principal(), reference("person:a"));
}

#[test]
fn the_principal_of_the_request_is_not_believed_only_the_parent_counts() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let parent = parent_of(&minter, "person:a");
    let mut request = run_ask(RUN);
    request.delegated = Some(reference("person:mallory"));
    request.principal = Some(fs_core_value::PersonRef {
        id: reference("person:mallory"),
        kind: fs_core_value::PartyKind::Person,
        frozen_copy: None,
    });
    let signed = minter.mint_run(&request, &parent, &Yes).unwrap();
    let door = DoorClient::new(
        DoorKey::load(dir.path()).unwrap().public(),
        "host-x",
        counter,
    );
    let facts = ConnectionFacts {
        connection: request.connection,
        peer: peer(),
    };
    assert_eq!(
        *door.verify(&facts, Some(&signed)).unwrap().principal(),
        reference("person:a")
    );
}

#[test]
fn a_parent_that_another_key_signed_gives_no_stamp() {
    let counter = Counter::at(200);
    let (own, other) = (private_dir(), private_dir());
    let foreign = parent_of(&minter(&counter, &other), "person:a");
    assert_eq!(
        minter(&counter, &own)
            .mint_run(&run_ask(RUN), &foreign, &Yes)
            .unwrap_err(),
        declined("parent-invalid")
    );
}

#[test]
fn a_parent_with_a_changed_byte_gives_no_stamp() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let mut parent = parent_of(&minter, "person:a");
    parent.bytes[0] ^= 1;
    assert_eq!(
        minter.mint_run(&run_ask(RUN), &parent, &Yes).unwrap_err(),
        declined("parent-invalid")
    );
}

#[test]
fn an_ended_parent_gives_no_stamp() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let parent = parent_of(&minter, "person:a");
    counter.set(200 + 301);
    assert_eq!(
        minter.mint_run(&run_ask(RUN), &parent, &Yes).unwrap_err(),
        declined("parent-expired")
    );
}

#[test]
fn a_parent_of_an_older_rights_epoch_gives_no_stamp() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let parent = parent_of(&minter, "person:a");
    minter.raise_epoch().unwrap();
    assert_eq!(
        minter.mint_run(&run_ask(RUN), &parent, &Yes).unwrap_err(),
        declined("parent-stale")
    );
}

#[test]
fn a_second_ask_for_the_same_run_with_another_principal_is_refused_the_same_principal_passes() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let (by_a, by_b) = (
        parent_of(&minter, "person:a"),
        parent_of(&minter, "person:b"),
    );
    minter.mint_run(&run_ask(RUN), &by_a, &Yes).unwrap();
    assert_eq!(
        minter.mint_run(&run_ask(RUN), &by_b, &Yes).unwrap_err(),
        declined("principal-conflict")
    );
    minter.mint_run(&run_ask(RUN), &by_a, &Yes).unwrap();
}

#[test]
fn the_record_of_a_run_ends_with_its_parent() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let by_a = parent_of(&minter, "person:a");
    minter.mint_run(&run_ask(RUN), &by_a, &Yes).unwrap();
    counter.set(200 + 301);
    let by_b = parent_of(&minter, "person:b");
    minter.mint_run(&run_ask(RUN), &by_b, &Yes).unwrap();
}

#[test]
fn a_parent_not_yet_issued_on_this_counter_gives_no_stamp() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let minter = minter(&counter, &dir);
    let parent = parent_of(&minter, "person:a");
    counter.set(100);
    assert_eq!(
        minter.mint_run(&run_ask(RUN), &parent, &Yes).unwrap_err(),
        declined("parent-invalid")
    );
}

/// The same counter and key, but another boot: a parent of the earlier boot is no use after a restart.
struct OtherBoot(std::sync::Arc<Counter>);

impl fs_core_contract::TicksSource for OtherBoot {
    fn boot(&self) -> Option<fs_core_contract::BootId> {
        use fs_core_value::CheckedName as _;
        fs_core_contract::BootId::parse("boot-2").ok()
    }
    fn now(&self) -> Option<fs_core_contract::Ticks> {
        self.0.now()
    }
}

#[test]
fn a_parent_of_an_earlier_boot_gives_no_stamp() {
    let (counter, dir) = (Counter::at(200), private_dir());
    let parent = parent_of(&minter(&counter, &dir), "person:a");
    let later = Minter::new(
        DoorKey::load(dir.path()).unwrap(),
        std::sync::Arc::new(OtherBoot(counter)),
        std::time::Duration::from_secs(300),
        3,
    )
    .unwrap();
    assert_eq!(
        later.mint_run(&run_ask(RUN), &parent, &Yes).unwrap_err(),
        declined("parent-invalid")
    );
}
