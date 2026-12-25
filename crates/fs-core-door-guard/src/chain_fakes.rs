//! The fakes of the chain rows: a registry with no guard, a floor, an actor, a stopwatch that jumps, a module operator that can be told what to say.
//!
//! Pattern: Test Double (small hand-written fakes).

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use fs_core_contract::ActorId;
use fs_core_contract::names::{ParticipantName, SeatKind};
use fs_core_value::ObjectId;
use fs_core_value::{CheckedName, CommandWord, KindName, ModuleName};

use super::*;
use crate::{
    ActorsFloor, Digest, FactsFailure, GuardRef, GuardRevision, InstanceName, ModuleOperator,
    OperatorKind, OperatorRef, PositiveRef, RegistryError, Scope, guard_set_digest,
};

pub(super) struct Empty;
impl GuardRegistry for Empty {
    fn revision(&self) -> Result<GuardRevision, RegistryError> {
        Ok(GuardRevision::new(1))
    }
    fn bound_count(&self, _: GuardRevision) -> Result<u64, RegistryError> {
        Ok(0)
    }
    fn digest(&self, _: GuardRevision) -> Result<Digest, RegistryError> {
        Ok(guard_set_digest(&[]))
    }
    fn guards(&self, _: GuardRevision, _: &Target) -> Result<Vec<GuardRef>, RegistryError> {
        Ok(Vec::new())
    }
}

pub(super) struct Floor(Truth);
impl ActorsFloor for Floor {
    fn operator(&self) -> &OperatorRef {
        static_ref()
    }
    fn judge(&self, _: GuardRevision, _: &Target, _: &ActorId) -> Result<Truth, FactsFailure> {
        Ok(self.0)
    }
}

fn static_ref() -> &'static OperatorRef {
    use std::sync::OnceLock;
    static REF: OnceLock<OperatorRef> = OnceLock::new();
    REF.get_or_init(|| {
        OperatorRef::new(
            OperatorKind::fixed("guard.actors"),
            InstanceName::parse("floor").expect("a name"),
        )
    })
}

pub(super) struct Who(ActorId);
impl ActorFacts for Who {
    fn actor(&self) -> &ActorId {
        &self.0
    }
    fn holds(&self, _: GuardRevision, _: &PositiveRef) -> Result<Truth, FactsFailure> {
        Ok(Truth::No)
    }
}

pub(super) fn who() -> Who {
    Who(ActorId::seat(
        ParticipantName::parse("ada").expect("a name"),
        SeatKind::parse("ai").expect("a kind"),
    ))
}

/// A stopwatch that moves by `step` at every reading.
pub(super) struct Steps(Mutex<Duration>, Duration);

impl Steps {
    /// A stopwatch that moves by `step` at every reading.
    pub(super) fn jumping(step: Duration) -> Self {
        Self(Mutex::new(Duration::ZERO), step)
    }
}
impl Stopwatch for Steps {
    fn elapsed(&self) -> Duration {
        let mut now = self.0.lock().unwrap();
        *now += self.1;
        *now
    }
}

pub(super) fn quick() -> Steps {
    Steps::jumping(Duration::from_micros(1))
}

pub(super) fn mark() -> HighWaterMark {
    HighWaterMark::new(GuardRevision::new(1), 0, guard_set_digest(&[]))
}

pub(super) fn target(word: &str, kind: &str) -> Target {
    let mut id = [0_u8; 16];
    id[6] = 0x70;
    id[8] = 0x80;
    Target::object(
        crate::target::cap_for_tests(word),
        KindName::parse(kind).expect("a kind"),
        ObjectId::from_bytes(id).expect("an id"),
        Vec::new(),
    )
}

pub(super) fn scope(words: &[&str], kinds: &[&str]) -> Scope {
    Scope::new(
        words
            .iter()
            .map(|w| w.split_once('.').expect("module.word").1)
            .map(|w| CommandWord::parse(w).expect("a word"))
            .collect(),
        kinds
            .iter()
            .map(|k| KindName::parse(k).expect("a kind"))
            .collect(),
    )
}

pub(super) enum Mode {
    Say(Truth),
    Panic,
}

pub(super) struct Op {
    pub(super) kind: OperatorKind,
    pub(super) mode: Mode,
    pub(super) calls: Arc<AtomicU32>,
}

impl ModuleOperator for Op {
    fn kind(&self) -> &OperatorKind {
        &self.kind
    }
    fn judge(&self, _: &RequestFacts<'_>) -> Truth {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.mode {
            Mode::Say(truth) => truth,
            Mode::Panic => panic!("a module operator that panics"),
        }
    }
}

pub(super) fn module() -> ModuleName {
    ModuleName::parse("fs-module-note").expect("a module")
}

pub(super) fn register(
    ops: &mut ModuleOperators,
    mode: Mode,
    scope: Scope,
    bound: Duration,
) -> Arc<AtomicU32> {
    let calls = Arc::new(AtomicU32::new(0));
    let owns = Scope::new(
        vec![CommandWord::parse("update").expect("a word")],
        vec![KindName::parse("Note").expect("a kind")],
    );
    ops.register(
        module(),
        &owns,
        InstanceName::parse("tighten").expect("a name"),
        scope,
        bound,
        Box::new(Op {
            kind: OperatorKind::fixed("module.note-tighten"),
            mode,
            calls: Arc::clone(&calls),
        }),
    )
    .expect("registered");
    calls
}

pub(super) const BOUND: Duration = Duration::from_millis(50);

pub(super) fn chain(floor: Truth, modules: ModuleOperators) -> Chain {
    Chain::new(Evaluator::new(Box::new(Floor(floor))), modules)
}
