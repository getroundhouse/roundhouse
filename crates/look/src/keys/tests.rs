use std::collections::BTreeMap;

use gpui_kit::OperatingSystem;

use super::key::HEIGHT;
use super::{Key, KeyKind};
use crate::design_tokens::of_component;
use crate::spec_table;
use crate::traits::Reach;

#[test]
fn the_specs_table_has_every_kind_of_key_in_order() {
    let table: Vec<[String; 1]> = spec_table::rows("**Every kind of key, by its name.**");

    let kinds: Vec<[String; 1]> = KeyKind::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(table, kinds, "docs/spec/components.md's table of kinds of key, against crates/look/src/keys/mod.rs");
}

#[test]
fn a_keys_own_values_in_the_design_are_the_apps() {
    let height = ("Height".to_string(), f32::from(HEIGHT).to_string());

    for reach in Reach::ALL {
        assert_eq!(of_component("key", reach), BTreeMap::from([height.clone()]), "{reach:?}");
    }
}

#[test]
fn a_key_is_written_as_this_system_writes_it() {
    let (os, says) = if cfg!(target_os = "macos") {
        (OperatingSystem::Mac, vec!["⌘", "F"])
    } else {
        (OperatingSystem::Linux, vec!["Ctrl+F"])
    };

    assert_eq!(Key::parts("secondary-f", os), says);
}

#[test]
fn a_key_pressed_is_one_part_after_each_held() {
    if !cfg!(target_os = "macos") {
        return;
    }
    assert_eq!(Key::parts("shift-tab", OperatingSystem::Mac), ["⇧", "Tab"]);
    assert_eq!(Key::parts("cmd-shift-p", OperatingSystem::Mac), ["⇧", "⌘", "P"]);
    assert_eq!(Key::parts("enter", OperatingSystem::Mac), ["⏎"]);
}

#[test]
fn escape_is_written_esc() {
    let os = if cfg!(target_os = "macos") { OperatingSystem::Mac } else { OperatingSystem::Linux };
    assert_eq!(Key::parts("escape", os), ["Esc"]);
    if cfg!(target_os = "macos") {
        assert_eq!(Key::parts("shift-escape", os), ["⇧", "Esc"]);
    }
}

#[test]
fn what_isnt_a_key_has_no_parts() {
    assert!(Key::parts("not-a-key-at-all-", OperatingSystem::Mac).is_empty());
}
