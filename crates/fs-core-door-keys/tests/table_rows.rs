//! Rows of the one key table: the table reads, every entry is in the one spelling, the meta modifier reserves every combination, a
//! table that is smaller or malformed is refused as a whole, and the prompt keys answer.
//!
//! Pattern: Test rows over the built-in table and over made-up texts.

use fs_core_door_keys::{Answer, ReservedKeys, is_spelled};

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
fn the_prompt_keys_answer_and_other_keys_do_not() {
    let table = ReservedKeys::builtin();
    assert_eq!(table.prompt_answer("enter"), Some(Answer::Accept));
    assert_eq!(table.prompt_answer("escape"), Some(Answer::Deny));
    assert_eq!(table.prompt_answer("space"), None);
    assert!(
        table.is_reserved_while_prompt("ctrl-s"),
        "every shortcut is held back while a prompt is up"
    );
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
        (full.replace("accept", "maybe"), "an unknown answer"),
        (format!("{full}\nextra = 1\n"), "an unknown key"),
        (
            "format = \"fs-reserved-keys/1\"\n".to_owned(),
            "an empty table",
        ),
    ] {
        assert!(ReservedKeys::read(&text).is_err(), "{why}");
    }
}
