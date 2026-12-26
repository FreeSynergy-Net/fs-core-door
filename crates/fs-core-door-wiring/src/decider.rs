//! `ChainDecider`: the real `Decider` of the door socket.
//!
//! Pattern: Adapter (the door's `Decider` port over the guard chain) with a Chain of fail-closed checks: the audience the seat record
//! allows first, then the guard chain for the capability `fs-core-door` / `stamp` on the kind `host`, under a hard deadline of a
//! SEPARATE `Deadline` (never the one the hosts use for word calls). Any refusal, error, panic or timeout declines; the caller hears the
//! one equal refusal and the reason is only in the audit.

use std::sync::Arc;
use std::time::Instant;

use fs_core_contract::names::SeatKind;
use fs_core_contract::{Acting, ActorId};
use fs_core_door_guard::{
    Capability, Deadline, GuardRegistry, HighWaterMark, RefusalCode, Stopwatch, Target,
};
use fs_core_door_service::{Decider, Declined, MintRequest};
use fs_core_value::{CheckedName as _, CommandWord, KindName, ModuleName, PartyKind, PersonRef};

use crate::{MintFacts, PeerImages, RightsSource, SeatRecords};

/// The monotonic stopwatch of the chain: time since it was made, never going back.
pub struct InstantWatch(Instant);

impl InstantWatch {
    /// A stopwatch that starts now.
    #[must_use]
    pub fn start() -> Self {
        Self(Instant::now())
    }
}

impl Stopwatch for InstantWatch {
    fn elapsed(&self) -> std::time::Duration {
        self.0.elapsed()
    }
}

/// The decision of a mint: may this seat have a stamp for this host.
pub struct ChainDecider {
    deadline: Deadline,
    registry: Arc<dyn GuardRegistry>,
    rights: Arc<dyn RightsSource>,
    records: Arc<dyn SeatRecords>,
    images: Arc<dyn PeerImages>,
    mark: HighWaterMark,
    target: Target,
}

impl ChainDecider {
    /// A decider over a deadline of its own, the registry at one revision (an empty registry at revision 0 with `HighWaterMark::never()`
    /// mints from the compiled floor alone, so the first stamps can be made at boot), the rights, the seat records and the image
    /// measurement. `None` only if the fixed names of the target do not parse (a bug, never data).
    #[must_use]
    pub fn new(
        deadline: Deadline,
        registry: Arc<dyn GuardRegistry>,
        rights: Arc<dyn RightsSource>,
        records: Arc<dyn SeatRecords>,
        images: Arc<dyn PeerImages>,
        mark: HighWaterMark,
    ) -> Option<Self> {
        // The capability of a mint, with no object: hosts have no object id today (a card makes the audience part of the target when they
        // do); the audience is checked against the seat record before the guard.
        let target = Target::capability(
            Capability::new(
                ModuleName::parse("fs-core-door").ok()?,
                CommandWord::parse("stamp").ok()?,
            ),
            KindName::parse("host").ok()?,
        );
        Some(Self {
            deadline,
            registry,
            rights,
            records,
            images,
            mark,
            target,
        })
    }

    fn judge(&self, actor: ActorId, origin: Acting, is_run: bool) -> Result<(), Declined> {
        let facts = MintFacts::new(actor, origin, is_run, Arc::clone(&self.rights));
        self.deadline
            .judge(
                Arc::clone(&self.registry),
                Arc::new(facts),
                self.mark.clone(),
                self.target.clone(),
                Arc::new(InstantWatch::start()),
            )
            .map(|_| ())
            .map_err(|refused| {
                Declined(match refused.refusal_code() {
                    RefusalCode::ModuleTimedOut => "chain-timeout",
                    _ => "chain-refused",
                })
            })
    }
}

/// The actor of a request, as the guard knows it: a person by reference, a seat by its name and kind. A request without a seat name
/// that is not a person has no actor.
fn actor_of(ask: &MintRequest) -> Option<ActorId> {
    match ask.acting {
        Acting::Person => Some(ActorId::Person(person(&ask.caller))),
        Acting::Ai | Acting::Machine => {
            let kind = if ask.acting == Acting::Ai {
                "ai"
            } else {
                "machine"
            };
            Some(ActorId::seat(
                ask.seat.clone()?,
                SeatKind::parse(kind).ok()?,
            ))
        }
        // A run is not a seat: it is judged as the person it acts for, with the origin of its chain.
        Acting::Run => Some(ActorId::Person(person(&ask.principal.as_ref()?.id))),
        // `Acting` may grow: a kind this code does not know has no actor.
        _ => None,
    }
}

fn person(id: &fs_core_value::Reference) -> PersonRef {
    PersonRef {
        id: id.clone(),
        kind: PartyKind::Person,
        frozen_copy: None,
    }
}

impl Decider for ChainDecider {
    /// The rights epoch is not read here: the stamp the minter makes carries it, and a client refuses a stamp older than the epoch it heard, so
    /// revocation travels with the stamp, not with this decision.
    fn decide(&self, ask: &MintRequest, origin: Acting, _epoch: u64) -> Result<(), Declined> {
        // 1. The audience: the seat record names the hosts the seat may ask a stamp for; anything else is refused before the guard.
        let image = self
            .images
            .image_of(&ask.peer)
            .ok_or(Declined("peer-unmeasured"))?;
        let audiences = self
            .records
            .audiences_of(ask.peer.uid, &image)
            .map_err(|_| Declined("records-unreadable"))?
            .ok_or(Declined("no-record"))?;
        if !audiences.contains(&ask.audience) {
            return Err(Declined("audience-not-allowed"));
        }
        // 2. The guard chain for the one who asks (the origin of a run comes from the verified parent: the minter gives it here).
        let actor = actor_of(ask).ok_or(Declined("no-actor"))?;
        self.judge(actor, origin, ask.acting == Acting::Run)?;
        // 3. A delegated request is judged a second time as the person delegated for, asking directly: both must pass.
        if let Some(person_ref) = &ask.delegated {
            let delegate = ActorId::Person(person(person_ref));
            self.judge(delegate, Acting::Person, false)?;
        }
        Ok(())
    }
}
