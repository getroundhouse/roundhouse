//! Screens draw with the design system's components rather than the kit's parts they hold, as
//! `docs/standards/components.md` says.

use std::collections::BTreeSet;
use std::path::Path;

use super::rust_standards::{add_rust_files, covered_crates};
use super::workspace::workspace;

/// `allowed` is where it's used other than through the component, as (path from the repo root, why). A path that ends
/// in `/` is a folder, and covers everything in it.
struct KitPart {
    named: &'static str,
    instead: &'static str,
    allowed: &'static [(&'static str, &'static str)],
}

const KIT_BUTTON: KitPart =
    KitPart { named: "component::button", instead: "look::button", allowed: KIT_BUTTON_ALLOWED };

const KIT_KEY: KitPart = KitPart {
    named: "component::kbd",
    instead: "look::key",
    allowed: &[("crates/look/src/keys/", "the component library's key, which writes a key as the kit does")],
};

/// Named by the call that makes it, since ordinary fields keep their own `InputState`.
const KIT_INPUT: KitPart = KitPart {
    named: "Input::new(",
    instead: "look::field",
    allowed: &[
        ("crates/look/src/fields/", "the component library's field, which holds the kit's input"),
        (
            "crates/client-transcript/src/questions/panel/options.rs",
            "a secret answer is masked and lines up with the question's options",
        ),
    ],
};

const KIT_TEXTAREA: KitPart = KitPart {
    named: "Textarea::new(",
    instead: "client_ui::MessageEditor",
    allowed: &[("crates/client-ui/src/message_editor.rs", "the editor shares link chips and dictation across views")],
};

const KIT_TEXTAREA_STATE: KitPart = KitPart { named: "TextareaState::new(", ..KIT_TEXTAREA };

const KIT_SWITCH: KitPart = KitPart {
    named: "component::switch",
    instead: "look::toggle",
    allowed: &[("crates/look/src/toggles/", "the component library's toggle, which holds the kit's switch")],
};

/// Choosing one of a few is a `look::Switch`.
const KIT_RADIO: KitPart = KitPart { named: "component::radio", instead: "look::switch", allowed: &[] };

const KIT_DIALOG: KitPart = KitPart {
    named: "component::dialog",
    instead: "look::dialog",
    allowed: &[
        ("crates/look/src/dialogs/", "the component library's dialogs, which hold the kit's"),
        (
            "apps/desktop/tests/ui/support/new_workspace.rs",
            "a test's wait for the new-workspace dialog to finish coming in, which takes as long as the kit's says",
        ),
    ],
};

const KIT_OPEN_DIALOG: KitPart = KitPart {
    named: ".open_dialog(",
    instead: "look::open_dialog",
    allowed: &[("crates/look/src/dialogs/", "the component library's dialogs, which open the kit's")],
};

/// The app's own dialogs look and answer like the rest of it. A prompt to the system takes how urgent it is, so that's
/// what names it.
const SYSTEM_ALERT: KitPart = KitPart { named: "PromptLevel", instead: "crate::asking::ask", allowed: &[] };

const KIT_TOOLTIP: KitPart = KitPart {
    named: "component::tooltip",
    instead: "look::tooltip",
    allowed: &[("crates/look/src/tooltips/", "the component library's tooltips, which style the kit's and make them")],
};

const KIT_MENU: KitPart = KitPart {
    named: "component::menu",
    instead: "look::menu_row",
    allowed: &[
        ("crates/look/src/menus/", "the component library's menu, which fills the kit's and sets how every one looks"),
        ("crates/look/src/controls/", "the component library's button, which opens a menu with the kit's"),
        ("apps/desktop/src/menus/", "the app's menus off the Mac, each the kit's, with its submenus and keys"),
        ("apps/desktop/src/app/menu_button.rs", "the menu bar off the Mac, whose buttons hold their menus open"),
        (
            "apps/desktop/src/sidebar/hub.rs",
            "the hub switcher, the kit's button drawn as a field, which opens a look::Menu with the kit's",
        ),
        (
            "apps/desktop/src/workspace_pane/closed.rs",
            "the closed chats' button, the kit's, lit by its icon, which opens a look::Menu with the kit's",
        ),
    ],
};

const KIT_BUTTON_ALLOWED: &[(&str, &str)] = &[
    ("crates/look/src/controls/", "the component library's button, which holds the kit's"),
    (
        "crates/look/src/hand.rs",
        "its tests, of the hand and greying out on the kit's own button, which keeps the arrow",
    ),
    (
        "apps/desktop/src/sidebar/hub.rs",
        "the hub switcher, a choice drawn as a field, which the fields' component will draw",
    ),
    ("apps/desktop/src/workspace_pane/closed.rs", "closed chats, lit by its icon rather than a fill under the pointer"),
    (
        "crates/client-transcript/src/list/transcript_list.rs",
        "the button back to a chat's end, edged over the chat's text, which keeps its look as it fades out",
    ),
];

const ALL_PARTS: &[KitPart] = &[
    KIT_BUTTON,
    KIT_KEY,
    KIT_INPUT,
    KIT_TEXTAREA,
    KIT_TEXTAREA_STATE,
    KIT_SWITCH,
    KIT_MENU,
    KIT_DIALOG,
    KIT_OPEN_DIALOG,
    SYSTEM_ALERT,
    KIT_TOOLTIP,
    KIT_RADIO,
];

/// Whether `line` names `path` in code, rather than in a string, such as a made-up file a test shows.
fn names_in_code(line: &str, path: &str) -> bool {
    line.match_indices(path).any(|(at, _)| line[..at].matches('"').count().is_multiple_of(2))
}

/// Scan the workspace once for all parts so nextest only reads each file once.
fn all_uses() -> Vec<BTreeSet<String>> {
    let metadata = workspace();
    let root = Path::new(metadata["workspace_root"].as_str().unwrap());
    let mut files = Vec::new();
    for dir in covered_crates(metadata) {
        add_rust_files(&dir, &mut files);
    }
    let mut found = vec![BTreeSet::new(); ALL_PARTS.len()];
    for file in &files {
        let text = std::fs::read_to_string(file).unwrap();
        let mut relative: Option<String> = None;
        for (part, uses) in ALL_PARTS.iter().zip(&mut found) {
            if text.contains(part.named) && text.lines().any(|line| names_in_code(line, part.named)) {
                let path =
                    relative.get_or_insert_with(|| file.strip_prefix(root).unwrap().display().to_string()).clone();
                uses.insert(path);
            }
        }
    }
    found
}

/// Each place `part`'s list names still has to use it.
fn check_part(part: &KitPart, using: &BTreeSet<String>, violations: &mut Vec<String>) {
    // A part nothing may use but its component is found there, so finding none means the search went wrong.
    if !part.allowed.is_empty() && using.is_empty() {
        violations.push(format!("found nothing using {}, so this isn't looking in the right place", part.named));
    }
    let allowed = |path: &str, (place, _): &(&str, &str)| match place.strip_suffix('/') {
        Some(folder) => path.starts_with(&format!("{folder}/")),
        None => path == *place,
    };
    let unexplained: Vec<_> =
        using.iter().filter(|path| !part.allowed.iter().any(|entry| allowed(path, entry))).collect();
    if !unexplained.is_empty() {
        violations.push(format!("these use the kit's {}, so use `{}`: {unexplained:?}", part.named, part.instead));
    }
    let stale: Vec<_> = part.allowed.iter().filter(|entry| !using.iter().any(|path| allowed(path, entry))).collect();
    if !stale.is_empty() {
        violations.push(format!("these don't use the kit's {} now, so take them off its list: {stale:?}", part.named));
    }
}

#[test]
fn only_the_component_library_uses_the_kits_parts() {
    let uses = all_uses();
    assert!(uses[0].len() > 2, "found too few button uses, so this isn't looking in the right place");
    let mut violations = Vec::new();
    for (part, using) in ALL_PARTS.iter().zip(&uses) {
        check_part(part, using, &mut violations);
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

#[test]
fn a_path_in_a_string_isnt_a_use() {
    // Made from the path, so this file doesn't name it in code.
    let used = format!("use gpui_kit::{}::Button;", KIT_BUTTON.named);
    assert!(names_in_code(&used, KIT_BUTTON.named));
    assert!(!names_in_code(&format!("tool_result(\"1\", \"{used}\")"), KIT_BUTTON.named));
}
