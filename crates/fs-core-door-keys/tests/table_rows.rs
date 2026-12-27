//! Rows of the one key table: the table reads, every entry is in the one spelling, the meta modifier reserves every combination, a
//! table that is smaller or malformed is refused as a whole, and the prompt keys answer.
//!
//! Pattern: Test rows over the built-in table and over made-up texts.

use std::time::Duration;

use fs_core_door_keys::{Action, Focus, KeyPress, Outcome, Prompt, ReservedKeys, is_spelled};

#[test]
fn the_builtin_table_reads_and_keeps_the_chords_of_the_operating_system() {
    let table = ReservedKeys::builtin();
    for key in ["ctrl-alt-delete", "ctrl-alt-backspace", "ctrl-alt-escape"] {
        assert!(table.is_reserved(key), "{key}");
    }
    assert_eq!(table.reserved_modifiers(), ["meta"]);
}

#[test]
fn every_combination_with_the_meta_modifier_is_reserved_and_an_ordinary_shortcut_is_not() {
    let table = ReservedKeys::builtin();
    for key in [
        "meta-l",
        "ctrl-meta-t",
        "ctrl-alt-shift-meta-x",
        "meta-arrow-left",
    ] {
        assert!(table.is_reserved(key), "{key}");
    }
    for key in ["ctrl-s", "alt-f4", "ctrl-shift-a", "arrow-left", "meta"] {
        assert!(!table.is_reserved(key) || key == "meta", "{key}");
    }
}

#[test]
fn a_key_that_is_not_in_the_one_spelling_is_reserved_never_handed_out() {
    let table = ReservedKeys::builtin();
    for key in ["Ctrl-S", "shift-ctrl-s", "ctrl+s", "ctrl--s", "", "ctrl-"] {
        assert!(table.is_reserved(key), "{key:?}");
    }
}

#[test]
fn the_spelling_is_modifiers_in_order_then_the_key_in_kebab_case() {
    for ok in [
        "ctrl-s",
        "ctrl-alt-delete",
        "enter",
        "arrow-left",
        "ctrl-shift-arrow-left",
        "f4",
    ] {
        assert!(is_spelled(ok), "{ok}");
    }
    for bad in [
        "alt-ctrl-s",
        "ctrl-ctrl-s",
        "Ctrl-s",
        "ctrl+s",
        "ctrl",
        "ctrl-alt",
        "a b",
    ] {
        assert!(!is_spelled(bad), "{bad}");
    }
}

#[test]
fn the_prompt_keys_have_their_actions_and_everything_else_is_held_back() {
    let table = ReservedKeys::builtin();
    assert_eq!(table.prompt_action("enter"), Some(Action::ActivateFocused));
    assert_eq!(table.prompt_action("escape"), Some(Action::Deny));
    assert_eq!(table.prompt_action("tab"), Some(Action::FocusNext));
    assert_eq!(
        table.prompt_action("shift-tab"),
        Some(Action::FocusPrevious)
    );
    assert_eq!(
        table.prompt_action("arrow-left"),
        Some(Action::FocusPrevious)
    );
    assert_eq!(table.prompt_action("arrow-right"), Some(Action::FocusNext));
    assert_eq!(table.prompt_action("space"), None);
    assert!(table.is_reserved_while_prompt("ctrl-s"));
    assert_eq!(table.arm_after(), Duration::from_millis(750));
}

fn press(key: &str) -> KeyPress<'_> {
    KeyPress {
        key,
        repeat: false,
        down_before_drawn: false,
    }
}

fn at(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

#[test]
fn enter_that_comes_too_early_is_held_or_repeats_does_nothing_on_either_button() {
    let mut prompt = Prompt::drawn(ReservedKeys::builtin(), at(1000));
    assert_eq!(prompt.focus(), Focus::Deny);
    assert_eq!(
        prompt.press(&press("enter"), at(1010)),
        Outcome::Nothing,
        "early on Deny"
    );
    let repeat = KeyPress {
        repeat: true,
        ..press("enter")
    };
    assert_eq!(
        prompt.press(&repeat, at(3000)),
        Outcome::Nothing,
        "a repeat on Deny"
    );
    let held = KeyPress {
        down_before_drawn: true,
        ..press("enter")
    };
    assert_eq!(
        prompt.press(&held, at(3000)),
        Outcome::Nothing,
        "a held key on Deny"
    );
    assert_eq!(
        prompt.press(&press("enter"), at(3000)),
        Outcome::Denied,
        "a deliberate Enter on Deny denies once armed"
    );
    assert_eq!(
        prompt.press(&press("escape"), at(1011)),
        Outcome::Denied,
        "Escape denies at once"
    );
}

#[test]
fn a_pointer_press_has_the_same_guard_and_deny_always_works() {
    let mut prompt = Prompt::drawn(ReservedKeys::builtin(), at(1000));
    assert_eq!(
        prompt.pointer(Focus::Accept, false, at(1100)),
        Outcome::Nothing,
        "too early"
    );
    assert_eq!(
        prompt.pointer(Focus::Accept, true, at(3000)),
        Outcome::Nothing,
        "the press began before the prompt was drawn"
    );
    assert_eq!(
        prompt.pointer(Focus::Accept, false, at(1750)),
        Outcome::Accepted
    );
    assert_eq!(prompt.pointer(Focus::Deny, true, at(1001)), Outcome::Denied);
}

#[test]
fn tab_then_enter_accepts_only_after_the_guard_time_and_never_on_a_repeat_or_a_held_key() {
    let table = ReservedKeys::builtin();
    let mut prompt = Prompt::drawn(table, at(1000));
    assert_eq!(
        prompt.press(&press("tab"), at(1100)),
        Outcome::Moved(Focus::Accept)
    );
    assert_eq!(
        prompt.press(&press("enter"), at(1200)),
        Outcome::Nothing,
        "too early"
    );
    let repeat = KeyPress {
        repeat: true,
        ..press("enter")
    };
    assert_eq!(
        prompt.press(&repeat, at(2000)),
        Outcome::Nothing,
        "a repeat never answers"
    );
    let held = KeyPress {
        down_before_drawn: true,
        ..press("enter")
    };
    assert_eq!(
        prompt.press(&held, at(2000)),
        Outcome::Nothing,
        "a key already down never answers"
    );
    assert_eq!(
        prompt.press(&press("enter"), at(1849)),
        Outcome::Nothing,
        "one millisecond short of the guard from the moment Accept got the focus"
    );
    assert_eq!(prompt.press(&press("enter"), at(1850)), Outcome::Accepted);
}

#[test]
fn escape_denies_at_once_and_a_key_that_is_not_the_prompts_does_nothing() {
    let mut prompt = Prompt::drawn(ReservedKeys::builtin(), at(0));
    assert_eq!(
        prompt.press(&press("tab"), at(10)),
        Outcome::Moved(Focus::Accept)
    );
    assert_eq!(prompt.press(&press("escape"), at(11)), Outcome::Denied);
    assert_eq!(prompt.press(&press("ctrl-s"), at(12)), Outcome::Nothing);
    assert_eq!(prompt.press(&press("space"), at(13)), Outcome::Nothing);
}

#[test]
fn a_table_that_is_malformed_or_smaller_than_the_rules_is_refused_as_a_whole() {
    let full = include_str!("../data/reserved-keys.toml");
    assert!(ReservedKeys::read(full).is_ok());
    for (text, why) in [
        (
            full.replace("fs-reserved-keys/1", "other/1"),
            "another format",
        ),
        (
            full.replace("ctrl-alt-delete", "Ctrl+Alt+Delete"),
            "a chord not in the spelling",
        ),
        (full.replace("meta", "hyper"), "an unknown modifier"),
        (full.replace("focus-next", "maybe"), "an unknown action"),
        (
            full.replace("arm_after_ms = 750", "arm_after_ms = 10"),
            "a guard time that is too short",
        ),
        (format!("{full}\nextra = 1\n"), "an unknown key"),
        (
            "format = \"fs-reserved-keys/1\"\n".to_owned(),
            "an empty table",
        ),
    ] {
        assert!(ReservedKeys::read(&text).is_err(), "{why}");
    }
}

#[test]
fn the_guard_starts_again_every_time_accept_gets_the_focus() {
    let mut prompt = Prompt::drawn(ReservedKeys::builtin(), at(0));
    // long after the prompt was drawn, Tab then an immediate Enter must not accept
    assert_eq!(
        prompt.press(&press("tab"), at(10_000)),
        Outcome::Moved(Focus::Accept)
    );
    assert_eq!(prompt.press(&press("enter"), at(10_001)), Outcome::Nothing);
    assert_eq!(prompt.press(&press("enter"), at(10_750)), Outcome::Accepted);
    // leave and come back: the guard starts again
    assert_eq!(
        prompt.press(&press("shift-tab"), at(11_000)),
        Outcome::Moved(Focus::Deny)
    );
    assert_eq!(
        prompt.press(&press("tab"), at(11_001)),
        Outcome::Moved(Focus::Accept)
    );
    assert_eq!(prompt.press(&press("enter"), at(11_002)), Outcome::Nothing);
}
