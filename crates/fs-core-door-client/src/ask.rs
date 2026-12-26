//! The ask for a stamp, on the wire, and the host-side call that sends it to the door socket.
//!
//! Pattern: Proxy (`request_stamp` looks like a plain call over the connector's client). Deviation: none.

use std::io::{Read, Write};

use fs_core_connector::{CallError, Client, Message, Signed};
use fs_core_contract::ConnectionId;
use fs_core_contract::names::HostName;
use fs_core_value::CheckedName as _;
use fs_core_value::Reference;

use crate::{Reason, Refused};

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
    /// The stamp of a RUN: the run and the verified call it starts from. A run ask never names a person to act for.
    pub run: Option<RunOf>,
}

/// What a run stamp is asked for: the reference of the run (the caller of its stamp) and the PARENT stamp, the [`Signed`] of the
/// verified call the run starts from. The door checks its own signature on the parent and takes the principal from it, never from a
/// field the host sends.
#[derive(Clone, Debug)]
pub struct RunOf {
    /// The reference of the run.
    pub run: Reference,
    /// The stamp of the call the run starts from.
    pub parent: Signed,
}

impl PartialEq for RunOf {
    fn eq(&self, other: &Self) -> bool {
        self.run == other.run
            && self.parent.bytes == other.parent.bytes
            && self.parent.signature == other.parent.signature
    }
}

impl Eq for RunOf {}

impl Ask {
    /// The bytes of the ask; `None` when a text or the parent stamp is longer than the two-byte length of the wire can say (such an ask
    /// is never written cut).
    #[must_use]
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let mut out = vec![1];
        text(&mut out, self.audience.as_str())?;
        out.extend_from_slice(self.connection.as_bytes());
        match (&self.delegated, &self.run) {
            (None, None) => out.push(0),
            (Some(person), None) => {
                out.push(1);
                text(&mut out, &person.canonical())?;
            }
            // A run ask never names a person: the door takes the principal from the parent stamp.
            (_, Some(run)) => {
                out.push(2);
                text(&mut out, &run.run.canonical())?;
                out.extend_from_slice(&run.parent.signature);
                out.extend_from_slice(&u16::try_from(run.parent.bytes.len()).ok()?.to_be_bytes());
                out.extend_from_slice(&run.parent.bytes);
            }
        }
        Some(out)
    }

    /// Reads the ask strictly; `None` for anything else.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (version, rest) = bytes.split_first()?;
        let (audience, rest) = read_text(rest).filter(|_| *version == 1)?;
        let (id, rest) = rest.split_first_chunk::<16>()?;
        let (flag, rest) = rest.split_first()?;
        let (delegated, run) = match flag {
            0 if rest.is_empty() => (None, None),
            1 => {
                let (person, rest) = read_text(rest)?;
                rest.is_empty().then_some(())?;
                (Some(Reference::parse(&person).ok()?), None)
            }
            2 => {
                let (run, rest) = read_text(rest)?;
                let (signature, rest) = rest.split_first_chunk::<64>()?;
                let (bytes, rest) = read_bytes(rest)?;
                rest.is_empty().then_some(())?;
                let parent = Signed {
                    bytes,
                    signature: *signature,
                };
                (
                    None,
                    Some(RunOf {
                        run: Reference::parse(&run).ok()?,
                        parent,
                    }),
                )
            }
            _ => return None,
        };
        Some(Self {
            audience: HostName::parse(&audience).ok()?,
            connection: ConnectionId::from_bytes(*id),
            delegated,
            run,
        })
    }
}

fn text(out: &mut Vec<u8>, value: &str) -> Option<()> {
    out.extend_from_slice(&u16::try_from(value.len()).ok()?.to_be_bytes());
    out.extend_from_slice(value.as_bytes());
    Some(())
}

fn read_bytes(bytes: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    let length = usize::from(u16::from_be_bytes(*length));
    (rest.len() >= length).then_some(())?;
    let (value, rest) = rest.split_at(length);
    Some((value.to_vec(), rest))
}

fn read_text(bytes: &[u8]) -> Option<(String, &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<2>()?;
    let length = usize::from(u16::from_be_bytes(*length));
    (rest.len() >= length).then_some(())?;
    let (value, rest) = rest.split_at(length);
    Some((String::from_utf8(value.to_vec()).ok()?, rest))
}

/// Asks the door socket for a stamp: sends the [`Ask`] over a connection to the door and reads the stamp back. The caller of the
/// door is whoever holds the other end of `door`; what the stamp says about the caller comes from the door's own measurement.
///
/// The returned [`Signed`] is NOT checked by this call: it is the door's answer as it came. The host that later receives a call with
/// this stamp checks it with its own `DoorClient`; nothing here is a proof.
///
/// There is no time bound inside this call: it waits for the door as long as the stream waits. The caller sets the read and write
/// timeout on the stream of `door` (the connector's stream is a plain `Read + Write`); a stream without one can wait forever.
///
/// # Errors
/// [`Refused`] (always the same text): the door declined, the connection broke, or the answer carries no readable stamp; the cause is
/// [`Reason::Asked`] in the audit.
pub fn request_stamp<S: Read + Write>(door: &mut Client<S>, ask: &Ask) -> Result<Signed, Refused> {
    let no = || Refused::because(Reason::Asked);
    let body = ask.to_bytes().ok_or_else(no)?;
    let answer = door.call(None, body).map_err(|error| {
        let _: CallError = error;
        no()
    })?;
    Message::from_bytes(&answer)
        .and_then(|message| message.stamp)
        .ok_or_else(no)
}
