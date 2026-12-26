//! The door's own socket: a process asks for a stamp for a connection it holds to another host.
//!
//! Pattern: Adapter (the connector's serve loop in front of the minter) over a Strategy (`Seats`: who a measured process is). What the
//! door asks the minter for comes from its OWN measurement of the asking socket: the peer facts are the ones the connector measured at
//! accept, the caller, acting, seat and home are those of that peer's seat. The body of the ask only names WHAT the stamp is for:
//! the host (audience), the id that host gave the connection, and a person to act for. The host then checks those claims against its
//! own socket (S3), so a lie in the body gives a stamp that no host accepts.

use fs_core_connector::{Answer, Checker, ConnectionFacts, Handler, Message, Signed};
use fs_core_contract::Acting;
use fs_core_contract::ConnectionId;
use fs_core_contract::PeerFacts;
use fs_core_contract::names::HostName;
use fs_core_contract::names::ParticipantName;
use fs_core_value::CheckedName as _;
use fs_core_value::{PersonRef, Reference};

use crate::{Decider, MintRequest, Minter};

/// What the door knows about a process it measured: who it is.
#[derive(Clone, Debug)]
pub struct Seated {
    /// The actor.
    pub caller: Reference,
    /// In which way it acts.
    pub acting: Acting,
    /// Its seat, when it holds one.
    pub seat: Option<ParticipantName>,
    /// Its home.
    pub home: Option<Reference>,
    /// The person this actor answers to, from the door's own record of the seat or session (who gave the command or is
    /// accountable); `None` when the door has no such record. A person acting alone needs none.
    pub principal: Option<PersonRef>,
}

/// Which seat a measured process holds. A process the door does not know has none: it gets no stamp.
pub trait Seats {
    /// The seat of the measured peer, or `None`.
    fn seat_of(&self, peer: &PeerFacts) -> Option<Seated>;
}

/// The checker of the door socket: a stamp is what the asker WANTS here, so nothing is checked on the way in; the call is an ask and
/// carries what the connector measured at accept.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Asking;

/// What the handler of the door socket sees: the measured facts of the connection.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Asker(pub ConnectionFacts);

impl Checker for Asking {
    type Verified = Asker;
    type Reason = std::convert::Infallible;

    fn check(
        &self,
        facts: &ConnectionFacts,
        _signed: Option<&Signed>,
    ) -> Result<Asker, Self::Reason> {
        Ok(Asker(*facts))
    }
}

/// The ask on the wire: version byte 1, the audience (two-byte length and text), the 16 bytes of the connection id, a flag byte and,
/// when it is 1, the person to act for (two-byte length and text).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The host the stamp is for.
    pub audience: HostName,
    /// The id that host gave the connection.
    pub connection: ConnectionId,
    /// The person to act for (a delegated stamp).
    pub delegated: Option<Reference>,
}

impl Ask {
    /// The bytes of the ask.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![1];
        text(&mut out, self.audience.as_str());
        out.extend_from_slice(self.connection.as_bytes());
        match &self.delegated {
            None => out.push(0),
            Some(person) => {
                out.push(1);
                text(&mut out, &person.canonical());
            }
        }
        out
    }

    /// Reads the ask strictly; `None` for anything else.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (version, rest) = bytes.split_first()?;
        let (audience, rest) = read_text(rest).filter(|_| *version == 1)?;
        let (id, rest) = rest.split_first_chunk::<16>()?;
        let (flag, rest) = rest.split_first()?;
        let delegated = match flag {
            0 if rest.is_empty() => None,
            1 => {
                let (person, rest) = read_text(rest)?;
                rest.is_empty().then_some(())?;
                Some(Reference::parse(&person).ok()?)
            }
            _ => return None,
        };
        Some(Self {
            audience: HostName::parse(&audience).ok()?,
            connection: ConnectionId::from_bytes(*id),
            delegated,
        })
    }
}

fn text(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&u16::try_from(value.len()).unwrap_or(u16::MAX).to_be_bytes());
    out.extend_from_slice(value.as_bytes());
}

fn read_text(bytes: &[u8]) -> Option<(String, &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    let length = usize::from(u16::from_be_bytes(*length));
    (rest.len() >= length).then_some(())?;
    let (value, rest) = rest.split_at(length);
    Some((String::from_utf8(value.to_vec()).ok()?, rest))
}

/// The handler of the door socket: asks the seats, then the decider, then signs. Private: the only way to serve the door socket is
/// [`serve_door`], so the pass-everything checker of this socket cannot be wired into a host.
struct DoorHandler<'a, S: Seats, D: Decider> {
    minter: &'a Minter,
    seats: &'a S,
    decider: &'a D,
}

impl<S: Seats, D: Decider> Handler<Asker> for DoorHandler<'_, S, D> {
    fn handle(&self, asker: &Asker, body: &[u8]) -> Answer {
        let Some(ask) = Ask::from_bytes(body) else {
            return Answer::Refused("ask-unreadable");
        };
        let Some(seated) = self.seats.seat_of(&asker.0.peer) else {
            return Answer::Refused("peer-unknown");
        };
        let request = MintRequest {
            caller: seated.caller,
            acting: seated.acting,
            seat: seated.seat,
            delegated: ask.delegated,
            audience: ask.audience,
            home: seated.home,
            principal: seated.principal,
            peer: asker.0.peer,
            connection: ask.connection,
        };
        match self.minter.mint(&request, self.decider) {
            Ok(signed) => Answer::Body(
                Message {
                    stamp: Some(signed),
                    body: Vec::new(),
                }
                .to_bytes(),
            ),
            Err(crate::MintError::Declined(declined)) => Answer::Refused(declined.0),
            Err(_) => Answer::Refused("mint-failed"),
        }
    }
}

/// Serves one accepted connection of the door socket until the peer closes it: every ask gets a stamp bound to what the door
/// measured, or the one refusal.
///
/// # Errors
/// The frame error that ended the connection (a clean close is `Ok`).
pub fn serve_door<St, Se, De>(
    stream: &mut St,
    accepted: &fs_core_connector::Accepted,
    minter: &Minter,
    seats: &Se,
    decider: &De,
    audit: &dyn fs_core_connector::Audit,
) -> Result<(), fs_core_connector::frame::FrameError>
where
    St: std::io::Read + std::io::Write,
    Se: Seats,
    De: Decider,
{
    let handler = DoorHandler {
        minter,
        seats,
        decider,
    };
    fs_core_connector::serve(stream, accepted, &Asking, &handler, audit)
}
