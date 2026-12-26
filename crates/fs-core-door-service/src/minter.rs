//! `Minter`: the one place a stamp is signed, and only after the decider said yes.
//!
//! Pattern: Template Method (decide, then build, then sign: in that order, in one function) over a Strategy (the [`Decider`] is
//! the guard chain, the read model and the confirmations, behind one port). A stamp is bound to the connection, the audience and the
//! peer it is made for, to the boot of the counter, and to the rights epoch of the moment; its life is data, never over the ceiling.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ed25519_dalek::{Signature, Signer as _};
use fs_core_contract::Acting;
use fs_core_contract::ConnectionId;
use fs_core_contract::PeerFacts;
use fs_core_contract::Stamp;
use fs_core_contract::StampParts;
use fs_core_contract::Ticks;
use fs_core_contract::TicksSource;
use fs_core_contract::canonical::{DOMAIN_TAG, decode, encode};
use fs_core_contract::names::HostName;
use fs_core_contract::names::ParticipantName;
use fs_core_door_client::{EPOCH_DOMAIN_TAG, LIFE_CEILING, Signed, SignedEpoch, epoch_bytes};
use fs_core_value::{CheckedName as _, PartyKind, PersonRef, Reference};

use crate::DoorKey;

/// What a connection asks the door for. Nothing here is believed: the [`Decider`] judges it before anything is signed.
#[derive(Clone, Debug)]
pub struct MintRequest {
    /// The actor.
    pub caller: Reference,
    /// In which way it acts.
    pub acting: Acting,
    /// Its seat, when it holds one.
    pub seat: Option<ParticipantName>,
    /// The person it acts for (a delegated stamp), when it does.
    pub delegated: Option<Reference>,
    /// The one host the stamp is for.
    pub audience: HostName,
    /// The home of the actor.
    pub home: Option<Reference>,
    /// The person the actor answers to, from the door's own record (never from the body of the ask).
    pub principal: Option<PersonRef>,
    /// The peer facts the HOST measured on the socket.
    pub peer: PeerFacts,
    /// The id the host made for the connection.
    pub connection: ConnectionId,
}

/// The principal of the stamp, always from the door's own records and never from the body of the ask: a person acting alone is its
/// own principal; an AI, a machine or a run has the person its seat or session record names, and without a record, or with one that is not a
/// person, it gets no stamp (never a guess); an ask that names another person to act for than the record is refused.
fn principal_of(ask: &MintRequest) -> Result<Reference, Declined> {
    if ask.acting == Acting::Person {
        return match &ask.delegated {
            Some(other) if *other != ask.caller => Err(Declined("principal-conflict")),
            _ => Ok(ask.caller.clone()),
        };
    }
    let person = match &ask.principal {
        Some(record) if record.kind == PartyKind::Person => &record.id,
        Some(_) => return Err(Declined("principal-not-person")),
        None => return Err(Declined("principal-missing")),
    };
    // The record decides: an ask that names another person to act for is a conflict, never believed.
    match &ask.delegated {
        Some(other) if other != person => Err(Declined("principal-conflict")),
        _ => Ok(person.clone()),
    }
}

/// The decision said no. The code is for the door's own audit; the asker is told nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declined(pub &'static str);

/// Whether this connection may have this stamp: the guard chain, the read model and the confirmations of the door.
pub trait Decider {
    /// Judges the request under the rights epoch read ONCE before the decision; the stamp carries exactly that epoch.
    ///
    /// # Errors
    /// [`Declined`] with the code for the audit.
    fn decide(&self, ask: &MintRequest, epoch: u64) -> Result<(), Declined>;
}

/// Why nothing was signed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MintError {
    /// The decider said no.
    Declined(Declined),
    /// The configured life is zero, not whole milliseconds, or over the ceiling.
    BadLife,
    /// This family has no boot-time counter (fail closed).
    NoCounter,
    /// A value does not fit the canonical form, or no random bytes.
    Unsignable,
}

/// How many runs the door keeps a record of at the same time, unless the settings say another number. A run past the bound gets no stamp
/// (`runs-full`) until a parent ends; the bound is data, never a reason to forget a record early.
pub const DEFAULT_RUN_LIMIT: usize = 4096;

/// The signing side of the door.
pub struct Minter {
    key: DoorKey,
    ticks: Arc<dyn TicksSource>,
    life: Duration,
    epoch: AtomicU64,
    /// The door's own record of the runs it stamped: the run, its principal and when the record ends (the end of the parent stamp).
    runs: Mutex<HashMap<Reference, (Reference, Ticks)>>,
    /// How many runs the record holds at most (data; the default is [`DEFAULT_RUN_LIMIT`]).
    run_limit: usize,
}

impl Minter {
    /// A minter. `life` is the default life of a stamp (data, from the settings of the door); `epoch` is the rights epoch the door
    /// starts at (kept by the door across restarts, so it never goes back).
    ///
    /// # Errors
    /// [`MintError::BadLife`].
    pub fn new(
        key: DoorKey,
        ticks: Arc<dyn TicksSource>,
        life: Duration,
        epoch: u64,
    ) -> Result<Self, MintError> {
        let whole = life.subsec_nanos().is_multiple_of(1_000_000);
        if life.is_zero() || life > LIFE_CEILING || !whole {
            return Err(MintError::BadLife);
        }
        Ok(Self {
            key,
            ticks,
            life,
            epoch: AtomicU64::new(epoch),
            runs: Mutex::new(HashMap::new()),
            run_limit: DEFAULT_RUN_LIMIT,
        })
    }

    /// Another bound for the record of runs (data from the settings of the door).
    #[must_use]
    pub const fn with_run_limit(mut self, limit: usize) -> Self {
        self.run_limit = limit;
        self
    }

    /// The rights epoch now.
    #[must_use]
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    /// Mints the stamp of one connection: the decider first, then the stamp, then the signature.
    ///
    /// # Errors
    /// [`MintError`]; nothing is signed on an error.
    pub fn mint(&self, ask: &MintRequest, decider: &dyn Decider) -> Result<Signed, MintError> {
        // The epoch is read ONCE, before the decision, and the stamp carries that very value: a right that changes while the
        // decider runs raises the epoch, so a stamp made on the old decision is already older than the epoch clients hear.
        let epoch = self.epoch();
        decider.decide(ask, epoch).map_err(MintError::Declined)?;
        let principal = principal_of(ask).map_err(MintError::Declined)?;
        let (boot, now) = self.counter()?;
        let mut nonce = vec![0_u8; 16];
        rustix::rand::getrandom(&mut nonce, rustix::rand::GetRandomFlags::empty())
            .map_err(|_| MintError::Unsignable)?;
        let parts = StampParts {
            caller: ask.caller.clone(),
            acting: ask.acting,
            seat: ask.seat.clone(),
            delegated: ask.delegated.clone(),
            principal,
            audience: ask.audience.clone(),
            home: ask.home.clone(),
            peer: ask.peer,
            connection: ask.connection,
            boot,
            issued: now,
            expiry: now.checked_add(self.life).ok_or(MintError::Unsignable)?,
            rights_epoch: epoch,
            nonce,
            protected: Vec::new(),
        };
        let bytes = encode(&Stamp::from_parts(parts)).map_err(|_| MintError::Unsignable)?;
        Ok(Signed {
            signature: self.sign(DOMAIN_TAG, &bytes),
            bytes,
        })
    }

    /// Mints the stamp of a RUN: acting is `Run`, the caller is the reference of the run, the principal is the one of the PARENT stamp.
    /// The parent must carry the door's own signature, this boot, a life that has not ended and a rights epoch no older than now; the
    /// principal never comes from the request. The door keeps (run, principal) until the parent ends: another principal for the same
    /// run in that time is `principal-conflict`.
    ///
    /// # Errors
    /// [`MintError`]; nothing is signed and nothing is recorded on an error.
    pub fn mint_run(
        &self,
        ask: &MintRequest,
        parent: &Signed,
        decider: &dyn Decider,
    ) -> Result<Signed, MintError> {
        let no = |code| MintError::Declined(Declined(code));
        let mut message = Vec::with_capacity(DOMAIN_TAG.len() + parent.bytes.len());
        message.extend_from_slice(DOMAIN_TAG.as_bytes());
        message.extend_from_slice(&parent.bytes);
        self.key
            .public()
            .verify_strict(&message, &Signature::from_bytes(&parent.signature))
            .map_err(|_| no("parent-invalid"))?;
        let parent_stamp = decode(&parent.bytes).map_err(|_| no("parent-invalid"))?;
        let (boot, now) = self.counter()?;
        if *parent_stamp.boot() != boot || parent_stamp.issued() > now {
            return Err(no("parent-invalid"));
        }
        if parent_stamp.expiry() <= now {
            return Err(no("parent-expired"));
        }
        if parent_stamp.rights_epoch() < self.epoch() {
            return Err(no("parent-stale"));
        }
        // The asker must be the host the parent was made for: a seated peer that merely holds someone's stamp cannot start a run
        // as that person. The seat of the asker stays in the run stamp.
        if ask
            .seat
            .as_ref()
            .is_none_or(|seat| seat.as_str() != parent_stamp.audience().as_str())
        {
            return Err(no("parent-not-asker"));
        }
        // An AI or machine parent would lose its mark in a stamp that says only "run": refused, never laundered into a person's run.
        if !matches!(parent_stamp.acting(), Acting::Person | Acting::Run) {
            return Err(no("parent-acting"));
        }
        // The principal of a stamp is always a person (the client refuses any other shape), so the kind is `Person` by the rule of
        // the stamp itself, not by a choice here.
        let principal = parent_stamp.principal().clone();
        let mut run_ask = ask.clone();
        run_ask.acting = Acting::Run;
        run_ask.delegated = None;
        run_ask.principal = Some(PersonRef {
            id: principal.clone(),
            kind: PartyKind::Person,
            frozen_copy: None,
        });
        let signed = self.mint(&run_ask, decider)?;
        // Check and insert in ONE hold of the lock, after minting: two asks for the same run cannot both pass.
        let mut runs = self.runs.lock().unwrap_or_else(PoisonError::into_inner);
        runs.retain(|_, (_, ends)| *ends > now);
        match runs.get(&run_ask.caller) {
            Some((known, _)) if *known != principal => return Err(no("principal-conflict")),
            None if runs.len() >= self.run_limit => return Err(no("runs-full")),
            _ => {}
        }
        runs.insert(run_ask.caller, (principal, parent_stamp.expiry()));
        Ok(signed)
    }

    /// A right, seat, group or door rule changed: raises the epoch by one and returns the signed event to announce.
    ///
    /// # Errors
    /// [`MintError`].
    pub fn raise_epoch(&self) -> Result<SignedEpoch, MintError> {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.announce_epoch()
    }

    /// The signed event of the current epoch with a fresh issue time (clients need one within the ceiling to keep writes open).
    ///
    /// # Errors
    /// [`MintError`].
    pub fn announce_epoch(&self) -> Result<SignedEpoch, MintError> {
        let (boot, now) = self.counter()?;
        let bytes = epoch_bytes(&boot, self.epoch(), now).ok_or(MintError::Unsignable)?;
        Ok(SignedEpoch {
            signature: self.sign(EPOCH_DOMAIN_TAG, &bytes),
            bytes,
        })
    }

    fn counter(&self) -> Result<(fs_core_contract::BootId, Ticks), MintError> {
        let (Some(boot), Some(now)) = (self.ticks.boot(), self.ticks.now()) else {
            return Err(MintError::NoCounter);
        };
        // Whole milliseconds: the canonical form has no finer unit.
        let millis = u64::try_from(now.elapsed().as_millis()).map_err(|_| MintError::Unsignable)?;
        Ok((boot, Ticks::since_boot(Duration::from_millis(millis))))
    }

    fn sign(&self, tag: &str, bytes: &[u8]) -> [u8; 64] {
        let mut message = Vec::with_capacity(tag.len() + bytes.len());
        message.extend_from_slice(tag.as_bytes());
        message.extend_from_slice(bytes);
        self.key.signing().sign(&message).to_bytes()
    }
}
