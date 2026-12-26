//! Shared fakes: a counter, a private folder, a request, a decider.

#![allow(dead_code)]

use std::os::unix::fs::PermissionsExt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use fs_core_contract::Acting;
use fs_core_contract::BootId;
use fs_core_contract::ConnectionId;
use fs_core_contract::PeerFacts;
use fs_core_contract::Ticks;
use fs_core_contract::TicksSource;
use fs_core_contract::names::HostName;
use fs_core_door_service::{Decider, Declined, DoorKey, MintRequest, Minter};
use fs_core_value::CheckedName;
use fs_core_value::Reference;

pub struct Counter(pub Mutex<Option<Ticks>>);

impl Counter {
    pub fn at(secs: u64) -> Arc<Self> {
        Arc::new(Self(Mutex::new(Some(ms(secs * 1000)))))
    }
    pub fn set(&self, secs: u64) {
        *self.0.lock().unwrap() = Some(ms(secs * 1000));
    }
}

impl TicksSource for Counter {
    fn boot(&self) -> Option<BootId> {
        BootId::parse("boot-1").ok()
    }
    fn now(&self) -> Option<Ticks> {
        *self.0.lock().unwrap()
    }
}

pub fn ms(millis: u64) -> Ticks {
    Ticks::since_boot(Duration::from_millis(millis))
}

pub fn private_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}

pub fn peer() -> PeerFacts {
    PeerFacts {
        uid: 1000,
        pid: 42,
        started: ms(5),
    }
}

pub fn ask() -> MintRequest {
    MintRequest {
        caller: Reference::parse("person:a").unwrap(),
        acting: Acting::Person,
        seat: None,
        delegated: None,
        audience: HostName::parse("host-x").unwrap(),
        home: None,
        principal: None,
        peer: peer(),
        connection: ConnectionId::from_bytes([9; 16]),
    }
}

pub struct Yes;

impl Decider for Yes {
    fn decide(&self, _ask: &MintRequest, _epoch: u64) -> Result<(), Declined> {
        Ok(())
    }
}

pub struct No(pub &'static str);

impl Decider for No {
    fn decide(&self, _ask: &MintRequest, _epoch: u64) -> Result<(), Declined> {
        Err(Declined(self.0))
    }
}

pub fn minter(counter: &Arc<Counter>, dir: &tempfile::TempDir) -> Minter {
    Minter::new(
        DoorKey::create(dir.path()).unwrap(),
        counter.clone(),
        Duration::from_secs(300),
        3,
    )
    .unwrap()
}
