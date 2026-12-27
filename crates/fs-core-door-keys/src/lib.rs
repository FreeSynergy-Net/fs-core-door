//! The ONE table of the keys the trusted layer and the consent prompt keep.
//!
//! Pattern: Registry as data (the table is `data/reserved-keys.toml`, read once through the one TOML reader, checked, then held as a
//! value) behind a read-only Facade. The compositor and every other consumer READ this table; there is no second copy and no way to
//! remove a key: a consumer may only add keys of its own on top (settings add, never remove). Everything is fail closed: a table that
//! does not read, a key that is not in the one spelling, or a modifier that is not known refuses the table as a whole (the build of the
//! crate's own rows fails), never a smaller table.
//!
//! The spelling is the one of the engine contract: kebab case, modifiers in the order `ctrl`, `alt`, `shift`, `meta`, then the key,
//! joined by `-` (`ctrl-s`, `ctrl-alt-delete`, `enter`, `arrow-left`).
//!
//! Rules the table carries: (1) a chord is reserved always; (2) every key combination with a reserved modifier is reserved; (3) while a
//! consent prompt is up, the keys of the prompt are the prompt's and EVERY other shortcut is reserved too, so nothing can answer the
//! prompt or race it; (4) Enter activates the FOCUSED button (the focus starts on Deny), the Accept button arms only a guard time after
//! the prompt is fully drawn, a key already down or a repeat never answers, and Escape denies at once ([`Prompt`]).

#![deny(missing_docs)]
#![warn(clippy::pedantic)]

use std::sync::OnceLock;
use std::time::Duration;

mod prompt;

use fs_core_format_toml::parse_toml;
pub use prompt::{Focus, KeyPress, Outcome, Prompt};
use serde::Deserialize;

/// The format key of the table file.
pub const FORMAT: &str = "fs-reserved-keys/1";

/// The modifiers in their one order.
pub const MODIFIER_ORDER: [&str; 4] = ["ctrl", "alt", "shift", "meta"];

const TABLE: &str = include_str!("../data/reserved-keys.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    #[allow(dead_code, reason = "the format key is checked by the reader")]
    format: String,
    chord: Vec<RawChord>,
    prompt: Vec<RawPrompt>,
    guard: RawGuard,
    modifier: Vec<RawModifier>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGuard {
    arm_after_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawChord {
    key: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPrompt {
    key: String,
    action: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawModifier {
    name: String,
}

/// What a key of the consent prompt does.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Activates the focused button (accept only when it is the armed Accept button).
    ActivateFocused,
    /// Denies at once.
    Deny,
    /// Moves the focus to the next button.
    FocusNext,
    /// Moves the focus to the previous button.
    FocusPrevious,
}

/// The shortest and the longest guard time the table may name.
pub const GUARD_BOUNDS_MS: std::ops::RangeInclusive<u64> = 300..=5000;

/// The table could not be read or does not hold the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRefused {
    /// What is wrong, in plain words.
    pub reason: &'static str,
}

/// The keys the trusted layer keeps. Read-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReservedKeys {
    chords: Vec<String>,
    prompt: Vec<(String, Action)>,
    arm_after: Duration,
    modifiers: Vec<String>,
}

/// Whether `key` is in the one spelling: kebab case, known modifiers once each in their order, then exactly one key word.
#[must_use]
pub fn is_spelled(key: &str) -> bool {
    let mut parts: Vec<&str> = key.split('-').collect();
    let Some(last) = parts.pop() else {
        return false;
    };
    // a key word may itself contain `-` (`arrow-left`): take modifiers from the front while they are modifiers in order
    let mut next = 0;
    let mut rest = Vec::new();
    for part in parts {
        if rest.is_empty()
            && next < MODIFIER_ORDER.len()
            && let Some(at) = MODIFIER_ORDER[next..].iter().position(|m| *m == part)
        {
            next += at + 1;
            continue;
        }
        rest.push(part);
    }
    rest.push(last);
    let word = rest.join("-");
    !word.is_empty()
        && word.split('-').all(|piece| {
            !piece.is_empty()
                && piece
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
        && !word.split('-').any(|piece| MODIFIER_ORDER.contains(&piece))
}

impl ReservedKeys {
    /// The table of this build, read once and checked.
    ///
    /// # Panics
    /// Never for a build whose rows pass: the table is part of the crate and the rows read it.
    #[must_use]
    pub fn builtin() -> &'static Self {
        static TABLE_ONCE: OnceLock<ReservedKeys> = OnceLock::new();
        TABLE_ONCE.get_or_init(|| Self::read(TABLE).expect("the table of the crate reads"))
    }

    /// Reads a table text.
    ///
    /// # Errors
    /// [`TableRefused`] for text that does not read, a key that is not in the one spelling, an unknown modifier or answer, or an
    /// empty part (a table with no chord, no prompt key or no modifier is refused: it would silently keep nothing).
    pub fn read(text: &str) -> Result<Self, TableRefused> {
        let refuse = |reason| TableRefused { reason };
        let raw: Raw = parse_toml(text, FORMAT).map_err(|e| refuse(e.reason))?;
        if raw.chord.is_empty() || raw.prompt.is_empty() || raw.modifier.is_empty() {
            return Err(refuse("a part of the table is empty"));
        }
        let mut modifiers = Vec::new();
        for m in raw.modifier {
            if !MODIFIER_ORDER.contains(&m.name.as_str()) {
                return Err(refuse("an unknown modifier"));
            }
            modifiers.push(m.name);
        }
        let mut chords = Vec::new();
        for c in raw.chord {
            if !is_spelled(&c.key) {
                return Err(refuse("a chord is not in the one spelling"));
            }
            chords.push(c.key);
        }
        let mut prompt = Vec::new();
        for p in raw.prompt {
            if !is_spelled(&p.key) {
                return Err(refuse("a prompt key is not in the one spelling"));
            }
            let action = match p.action.as_str() {
                "activate-focused" => Action::ActivateFocused,
                "deny" => Action::Deny,
                "focus-next" => Action::FocusNext,
                "focus-previous" => Action::FocusPrevious,
                _ => return Err(refuse("an unknown action")),
            };
            prompt.push((p.key, action));
        }
        if !GUARD_BOUNDS_MS.contains(&raw.guard.arm_after_ms) {
            return Err(refuse("the guard time is outside its bounds"));
        }
        Ok(Self {
            chords,
            prompt,
            arm_after: Duration::from_millis(raw.guard.arm_after_ms),
            modifiers,
        })
    }

    /// The chords of the operating system, in the one spelling.
    #[must_use]
    pub fn chords(&self) -> &[String] {
        &self.chords
    }

    /// The modifiers whose every combination is reserved.
    #[must_use]
    pub fn reserved_modifiers(&self) -> &[String] {
        &self.modifiers
    }

    /// How long after the prompt is fully drawn the Accept button arms.
    #[must_use]
    pub const fn arm_after(&self) -> Duration {
        self.arm_after
    }

    /// What the key does while a consent prompt is up; `None` for a key that is not a key of the prompt.
    #[must_use]
    pub fn prompt_action(&self, key: &str) -> Option<Action> {
        self.prompt
            .iter()
            .find(|(own, _)| own == key)
            .map(|(_, action)| *action)
    }

    /// Whether `key` (in the one spelling) is reserved when NO prompt is up: a chord of the table, or a combination with a reserved
    /// modifier. A key that is not in the one spelling is reserved too (it cannot be told, so it is never handed out).
    #[must_use]
    pub fn is_reserved(&self, key: &str) -> bool {
        if !is_spelled(key) {
            return true;
        }
        if self.chords.iter().any(|chord| chord == key) {
            return true;
        }
        // the modifiers are the leading words that are modifiers; the last word is the key itself, never a modifier
        let words: Vec<&str> = key.split('-').collect();
        let leading = &words[..words.len() - 1];
        leading
            .iter()
            .take_while(|word| MODIFIER_ORDER.contains(word))
            .any(|word| self.modifiers.iter().any(|reserved| reserved == word))
    }

    /// Whether `key` is reserved WHILE a consent prompt is up: everything is (the prompt's own keys answer the prompt, every other
    /// shortcut is held back).
    #[must_use]
    pub fn is_reserved_while_prompt(&self, _key: &str) -> bool {
        true
    }
}
