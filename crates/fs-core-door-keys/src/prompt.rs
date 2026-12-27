//! The consent prompt as a pure state machine: what a key does while the prompt is up.
//!
//! Pattern: State over the one key table. The focus starts on Deny. Enter activates the focused button. The Accept button arms only a
//! guard time after the prompt is fully drawn; a key that was already down when the prompt appeared, and any repeat, never answers. Escape
//! denies at once (denying is always safe). Every key that is not a key of the table does nothing here (the compositor holds it back).

use std::time::Duration;

use crate::table::{Action, ReservedKeys};

/// The two buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// The Deny button (the focus starts here).
    Deny,
    /// The Accept button.
    Accept,
}

/// One key press as the compositor sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress<'a> {
    /// The key in the one spelling.
    pub key: &'a str,
    /// Whether this is a repeat of a held key.
    pub repeat: bool,
    /// Whether the key was already down before the prompt was fully drawn.
    pub down_before_drawn: bool,
}

/// What the press did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing (a key that is not the prompt's, a press too early, a repeat).
    Nothing,
    /// The focus moved.
    Moved(Focus),
    /// The person accepted: the ONLY way to this outcome.
    Accepted,
    /// The person denied.
    Denied,
}

/// The prompt, from the moment it is fully drawn.
#[derive(Debug)]
pub struct Prompt<'t> {
    table: &'t ReservedKeys,
    drawn_at: Duration,
    focus: Focus,
}

impl<'t> Prompt<'t> {
    /// A prompt fully drawn at `drawn_at` (the host's monotonic reading); the focus is on Deny.
    #[must_use]
    pub const fn drawn(table: &'t ReservedKeys, drawn_at: Duration) -> Self {
        Self {
            table,
            drawn_at,
            focus: Focus::Deny,
        }
    }

    /// The focused button.
    #[must_use]
    pub const fn focus(&self) -> Focus {
        self.focus
    }

    /// One key press at `now`.
    pub fn press(&mut self, press: &KeyPress<'_>, now: Duration) -> Outcome {
        let Some(action) = self.table.prompt_action(press.key) else {
            return Outcome::Nothing;
        };
        match action {
            Action::Deny => Outcome::Denied,
            Action::FocusNext | Action::FocusPrevious => {
                // two buttons: next and previous both go to the other one
                self.focus = match self.focus {
                    Focus::Deny => Focus::Accept,
                    Focus::Accept => Focus::Deny,
                };
                Outcome::Moved(self.focus)
            }
            Action::ActivateFocused => match self.focus {
                Focus::Deny => Outcome::Denied,
                Focus::Accept => {
                    let armed = now.saturating_sub(self.drawn_at) >= self.table.arm_after();
                    if armed && !press.repeat && !press.down_before_drawn {
                        Outcome::Accepted
                    } else {
                        Outcome::Nothing
                    }
                }
            },
        }
    }
}
