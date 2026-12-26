//! Pattern: Test rows (the session step: login, the check on every call, the epochs, the switches, the public words).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use fs_core_contract::names::ParticipantName;
use fs_core_contract::{ConnectionId, PeerFacts};
use fs_core_time::{BootId, Ticks, TicksSource};
use fs_core_value::{PartyKind, PersonRef, Reference};

use crate::{
    AI_CEILING, AiSeat, AiSeats, EpochStore, Epochs, LOGIN_NEEDED, Lifetime, Login, LoginNeeded,
    MAX_SESSIONS, Parts, PublicWords, SeatsFailure, SessionBook, StoreFailure, Switches,
    SwitchesFailure,
};

fn person(n: u8) -> PersonRef {
    PersonRef {
        id: Reference::parse(&format!(
            "urn:uuid:00000000-0000-4000-8000-0000000000{n:02}"
        ))
        .unwrap(),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

fn name(text: &str) -> ParticipantName {
    ParticipantName::from_spelling(text).unwrap()
}

struct Seats {
    list: Vec<AiSeat>,
    broken: Cell<bool>,
}

impl AiSeats for Seats {
    fn seat(&self, uid: u32, name: &ParticipantName) -> Result<Option<AiSeat>, SeatsFailure> {
        if self.broken.get() {
            return Err(SeatsFailure);
        }
        Ok(self
            .list
            .iter()
            .find(|s| s.uid == uid && &s.name == name)
            .cloned())
    }

    fn vouched_by(&self, voucher: &PersonRef) -> Result<Vec<ParticipantName>, SeatsFailure> {
        Ok(self
            .list
            .iter()
            .filter(|s| &s.voucher == voucher)
            .map(|s| s.name.clone())
            .collect())
    }
}

#[derive(Default)]
struct Store {
    map: RefCell<HashMap<String, u64>>,
    broken: Cell<bool>,
}

impl EpochStore for Store {
    fn read(&self, seat: &ParticipantName) -> Result<u64, StoreFailure> {
        if self.broken.get() {
            return Err(StoreFailure);
        }
        Ok(self
            .map
            .borrow()
            .get(&format!("{seat:?}"))
            .copied()
            .unwrap_or(0))
    }

    fn write(&self, seat: &ParticipantName, epoch: u64) -> Result<(), StoreFailure> {
        if self.broken.get() {
            return Err(StoreFailure);
        }
        self.map.borrow_mut().insert(format!("{seat:?}"), epoch);
        Ok(())
    }
}

struct Switch {
    mcp: Cell<Result<bool, SwitchesFailure>>,
    stop: Cell<Result<bool, SwitchesFailure>>,
}

impl Switches for Switch {
    fn mcp_enabled(&self) -> Result<bool, SwitchesFailure> {
        self.mcp.get()
    }

    fn stop_ai(&self) -> Result<bool, SwitchesFailure> {
        self.stop.get()
    }
}

struct Clock {
    boot: Mutex<BootId>,
    millis: AtomicU64,
    away: AtomicBool,
}

impl Clock {
    fn set_ticks(&self, at: Duration) {
        self.millis
            .store(u64::try_from(at.as_millis()).unwrap(), Ordering::SeqCst);
    }

    fn set_boot(&self, id: BootId) {
        *self.boot.lock().unwrap() = id;
    }

    fn set_away(&self, away: bool) {
        self.away.store(away, Ordering::SeqCst);
    }
}

impl TicksSource for Clock {
    fn read(&self) -> Option<(BootId, Ticks)> {
        (!self.away.load(Ordering::SeqCst)).then(|| {
            (
                self.boot.lock().unwrap().clone(),
                Ticks::since_boot(Duration::from_millis(self.millis.load(Ordering::SeqCst))),
            )
        })
    }
}

struct World {
    seats: Seats,
    store: Store,
    switches: Switch,
    clock: Clock,
    lifetime: Lifetime,
}

fn world() -> World {
    World {
        seats: Seats {
            list: vec![
                AiSeat {
                    name: name("claude-strategy"),
                    uid: 1000,
                    image_path: "/usr/bin/fs-starter".to_owned(),
                    voucher: person(1),
                    words: vec!["workflow.list".to_owned(), "workflow.run".to_owned()],
                },
                AiSeat {
                    name: name("claude-reader"),
                    uid: 1000,
                    image_path: "/usr/bin/fs-starter".to_owned(),
                    voucher: person(1),
                    words: vec!["workflow.list".to_owned()],
                },
                AiSeat {
                    name: name("other-seat"),
                    uid: 1000,
                    image_path: "/usr/bin/fs-starter".to_owned(),
                    voucher: person(2),
                    words: vec![],
                },
            ],
            broken: Cell::new(false),
        },
        store: Store::default(),
        switches: Switch {
            mcp: Cell::new(Ok(true)),
            stop: Cell::new(Ok(false)),
        },
        clock: Clock {
            boot: Mutex::new(BootId::parse("boot-1").unwrap()),
            millis: AtomicU64::new(100_000),
            away: AtomicBool::new(false),
        },
        lifetime: Lifetime::default_hour(),
    }
}

impl World {
    fn parts<'a>(&'a self, epochs: &'a Epochs<'a>) -> Parts<'a> {
        Parts {
            seats: &self.seats,
            epochs,
            switches: &self.switches,
            clock: &self.clock,
            lifetime: self.lifetime,
        }
    }
}

fn peer(pid: u32) -> PeerFacts {
    PeerFacts {
        uid: 1000,
        pid,
        started: Ticks::since_boot(Duration::from_secs(50)),
    }
}

fn connection(n: u8) -> ConnectionId {
    ConnectionId::from_bytes([n; 16])
}

fn ask(n: u8, as_name: &str) -> Login {
    Login {
        connection: connection(n),
        peer: peer(4242),
        image_path: "/usr/bin/fs-starter".to_owned(),
        name: name(as_name),
    }
}

#[test]
fn a_registered_seat_logs_in_and_every_check_finds_the_session() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let parts = w.parts(&epochs);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &parts).unwrap();
    let session = book.check(&connection(1), &peer(4242), &parts).unwrap();
    assert_eq!(session.name(), &name("claude-strategy"));
    assert_eq!(session.voucher(), &person(1));
    assert!(session.allows("workflow.run") && !session.allows("workflow.delete"));
}

#[test]
fn without_a_session_every_cause_is_the_same_login_needed() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let parts = w.parts(&epochs);
    let mut book = SessionBook::new();
    // no login at all
    let none = book.check(&connection(1), &peer(4242), &parts).map(|_| ());
    assert_eq!(none, Err(LoginNeeded));
    assert_eq!(LoginNeeded.to_string(), LOGIN_NEEDED);
    // an unknown name, a person's name, a wrong program, a wrong user all fail with the same value
    assert_eq!(
        book.login(&ask(2, "unknown-seat"), &parts),
        Err(LoginNeeded)
    );
    let mut other_image = ask(3, "claude-strategy");
    other_image.image_path = "/home/me/evil".to_owned();
    assert_eq!(book.login(&other_image, &parts), Err(LoginNeeded));
    let mut other_user = ask(4, "claude-strategy");
    other_user.peer.uid = 1001;
    assert_eq!(book.login(&other_user, &parts), Err(LoginNeeded));
    assert!(book.is_empty());
}

#[test]
fn a_session_used_from_another_connection_or_another_process_is_refused() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let parts = w.parts(&epochs);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &parts).unwrap();
    assert!(book.check(&connection(2), &peer(4242), &parts).is_err());
    assert!(
        book.check(&connection(1), &peer(4243), &parts).is_err(),
        "another process id"
    );
    let mut reused = peer(4242);
    reused.started = Ticks::since_boot(Duration::from_secs(60));
    assert!(
        book.check(&connection(1), &reused, &parts).is_err(),
        "a reused process id"
    );
    book.end(&connection(1));
    assert!(book.check(&connection(1), &peer(4242), &parts).is_err());
}

#[test]
fn the_session_ends_at_its_deadline_and_never_after_the_ceiling() {
    let mut w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    w.lifetime = Lifetime::new(Duration::from_hours(5));
    {
        let parts = w.parts(&epochs);
        book.login(&ask(1, "claude-strategy"), &parts).unwrap();
        let session = book.check(&connection(1), &peer(4242), &parts).unwrap();
        assert_eq!(
            session.ends(),
            Ticks::since_boot(Duration::from_secs(100) + AI_CEILING),
            "the setting is capped at one hour"
        );
    }
    w.clock.set_ticks(
        (Duration::from_secs(100) + AI_CEILING)
            .checked_sub(Duration::from_millis(1))
            .unwrap(),
    );
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_ok()
    );
    w.clock.set_ticks(Duration::from_secs(100) + AI_CEILING);
    assert_eq!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .map(|_| ()),
        Err(LoginNeeded)
    );
}

#[test]
fn a_shorter_setting_gives_a_shorter_session() {
    let mut w = world();
    w.lifetime = Lifetime::new(Duration::from_secs(60));
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &w.parts(&epochs))
        .unwrap();
    w.clock.set_ticks(Duration::from_secs(160));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err()
    );
}

#[test]
fn a_reboot_a_missing_clock_and_an_unreadable_store_close_the_session() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &w.parts(&epochs))
        .unwrap();
    w.clock.set_boot(BootId::parse("boot-2").unwrap());
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err(),
        "another boot"
    );
    w.clock.set_boot(BootId::parse("boot-1").unwrap());
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_ok()
    );
    w.clock.set_away(true);
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err(),
        "no clock"
    );
    w.clock.set_away(false);
    w.store.broken.set(true);
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err(),
        "store unreadable"
    );
    w.store.broken.set(false);
    w.seats.broken.set(true);
    assert_eq!(
        book.login(&ask(2, "claude-strategy"), &w.parts(&epochs)),
        Err(LoginNeeded),
        "seat store unreadable at login"
    );
}

#[test]
fn a_raised_epoch_makes_the_old_session_stale_on_the_next_call() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &w.parts(&epochs))
        .unwrap();
    book.login(&ask(2, "claude-reader"), &w.parts(&epochs))
        .unwrap();
    assert_eq!(epochs.raise(&name("claude-strategy")), Ok(1));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err()
    );
    assert!(
        book.check(&connection(2), &peer(4242), &w.parts(&epochs))
            .is_ok(),
        "only that seat"
    );
    // a new login after the raise works at the new epoch
    book.login(&ask(1, "claude-strategy"), &w.parts(&epochs))
        .unwrap();
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_ok()
    );
    assert_eq!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .unwrap()
            .epoch(),
        1
    );
}

#[test]
fn a_change_of_the_voucher_raises_every_seat_it_vouches_for_and_no_other() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    for (n, who) in [
        (1, "claude-strategy"),
        (2, "claude-reader"),
        (3, "other-seat"),
    ] {
        book.login(&ask(n, who), &w.parts(&epochs)).unwrap();
    }
    assert_eq!(epochs.raise_vouched(&w.seats, &person(1)), Ok(2));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err()
    );
    assert!(
        book.check(&connection(2), &peer(4242), &w.parts(&epochs))
            .is_err()
    );
    assert!(
        book.check(&connection(3), &peer(4242), &w.parts(&epochs))
            .is_ok(),
        "the seat of another person stays"
    );
}

#[test]
fn epochs_only_rise_and_a_failed_write_changes_nothing() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let seat = name("claude-strategy");
    assert_eq!(epochs.raise(&seat), Ok(1));
    assert_eq!(epochs.raise(&seat), Ok(2));
    assert_eq!(epochs.current(&seat), Ok(2));
    w.store.broken.set(true);
    assert_eq!(epochs.raise(&seat), Err(StoreFailure));
    w.store.broken.set(false);
    assert_eq!(epochs.current(&seat), Ok(2), "nothing was written");
    // the top of the number cannot wrap to zero
    w.store
        .map
        .borrow_mut()
        .insert(format!("{seat:?}"), u64::MAX);
    assert_eq!(epochs.raise(&seat), Err(StoreFailure));
    assert_eq!(epochs.current(&seat), Ok(u64::MAX));
}

#[test]
fn the_switches_are_read_live_and_a_switch_that_cannot_be_read_is_closed() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &w.parts(&epochs))
        .unwrap();
    w.switches.stop.set(Ok(true));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err(),
        "STOP AI pulled"
    );
    assert_eq!(
        book.login(&ask(2, "claude-strategy"), &w.parts(&epochs)),
        Err(LoginNeeded)
    );
    w.switches.stop.set(Ok(false));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_ok(),
        "read live: it opens again, the session was never cached closed"
    );
    w.switches.mcp.set(Ok(false));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err(),
        "fs.mcp.enabled off"
    );
    w.switches.mcp.set(Err(SwitchesFailure));
    assert!(
        book.check(&connection(1), &peer(4242), &w.parts(&epochs))
            .is_err(),
        "unreadable"
    );
    w.switches.mcp.set(Ok(true));
    w.switches.stop.set(Err(SwitchesFailure));
    assert_eq!(
        book.login(&ask(3, "claude-strategy"), &w.parts(&epochs)),
        Err(LoginNeeded)
    );
}

#[test]
fn a_new_login_on_a_connection_replaces_the_session_and_a_failed_one_leaves_none() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    book.login(&ask(1, "claude-strategy"), &w.parts(&epochs))
        .unwrap();
    book.login(&ask(1, "claude-reader"), &w.parts(&epochs))
        .unwrap();
    let s = book
        .check(&connection(1), &peer(4242), &w.parts(&epochs))
        .unwrap();
    assert_eq!(s.name(), &name("claude-reader"));
    assert_eq!(book.len(), 1);
    assert_eq!(
        book.login(&ask(1, "unknown-seat"), &w.parts(&epochs)),
        Err(LoginNeeded)
    );
    assert!(
        book.is_empty(),
        "a failed login does not keep the old session"
    );
}

#[test]
fn a_public_word_needs_the_sheet_and_the_door_list_and_a_module_cannot_make_its_own_word_public() {
    let list = PublicWords::standard();
    assert!(list.answers_without_session("help", true));
    assert!(list.answers_without_session("version", true));
    assert!(
        !list.answers_without_session("help", false),
        "the sheet says not public"
    );
    assert!(
        !list.answers_without_session("workflow.run", true),
        "not on the door list"
    );
    assert!(list.check_declared("help", true).is_ok());
    assert!(list.check_declared("workflow.run", false).is_ok());
    let refused = list.check_declared("workflow.run", true).unwrap_err();
    assert_eq!(refused.word, "workflow.run");
    assert!(!list.answers_without_session("workflow.list", true));
}

#[test]
fn the_public_list_parses_strictly_enough() {
    let list = PublicWords::parse("# c\n\n help \nwith space\nversion\n");
    assert!(
        list.answers_without_session("help", true) && list.answers_without_session("version", true)
    );
    assert!(!list.answers_without_session("with space", true));
}

#[test]
fn the_book_has_a_ceiling_and_a_login_sweeps_the_ended_sessions() {
    let w = world();
    let epochs = Epochs::new(&w.store);
    let mut book = SessionBook::new();
    let on = |n: usize| {
        let mut login = ask(1, "claude-reader");
        let bytes = u16::try_from(n).unwrap().to_be_bytes();
        let mut id = [0_u8; 16];
        id[..2].copy_from_slice(&bytes);
        login.connection = ConnectionId::from_bytes(id);
        login
    };
    for n in 0..MAX_SESSIONS {
        book.login(&on(n), &w.parts(&epochs)).unwrap();
    }
    assert_eq!(book.len(), MAX_SESSIONS);
    assert_eq!(
        book.login(&on(MAX_SESSIONS), &w.parts(&epochs)),
        Err(LoginNeeded),
        "past the ceiling a login is refused"
    );
    assert_eq!(
        book.login(&on(0), &w.parts(&epochs)),
        Ok(()),
        "a new login on a held connection replaces its session and needs no room"
    );
    w.clock.set_ticks(Duration::from_secs(100 + 2 * 3600));
    book.login(&on(MAX_SESSIONS), &w.parts(&epochs)).unwrap();
    assert_eq!(book.len(), 1, "the ended sessions were swept");
}
