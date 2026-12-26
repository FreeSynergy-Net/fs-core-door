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

/// Asks the door socket for a stamp: sends the [`Ask`] over a connection to the door and reads the stamp back. The caller of the
/// door is whoever holds the other end of `door`; what the stamp says about the caller comes from the door's own measurement.
///
/// # Errors
/// [`Refused`] (always the same text): the door declined, the connection broke, or the answer carries no readable stamp; the cause is
/// [`Reason::Asked`] in the audit.
pub fn request_stamp<S: Read + Write>(door: &mut Client<S>, ask: &Ask) -> Result<Signed, Refused> {
    let no = || Refused::because(Reason::Asked);
    let answer = door.call(None, ask.to_bytes()).map_err(|error| {
        let _: CallError = error;
        no()
    })?;
    Message::from_bytes(&answer)
        .and_then(|message| message.stamp)
        .ok_or_else(no)
}
