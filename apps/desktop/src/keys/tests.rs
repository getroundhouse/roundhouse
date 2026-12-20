use gpui_kit::TestAppContext;

use super::catalog::{Entry, Section};
use super::display::shortcuts;
use super::search::{Row, results};
use crate::app::hubs::SwitchHub;

#[gpui_kit::test]
fn the_reference_reads_the_registered_hub_order_aliases_and_terminal_exceptions(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        super::set(cx);
        let mac = cx.platform_info().is_mac();
        let modifier = if mac { "ctrl" } else { "alt" };
        let hub = |action: SwitchHub| shortcuts(&action, None, cx);
        assert_eq!(hub(SwitchHub::Next), [format!("{modifier}-backtick")]);
        assert_eq!(hub(SwitchHub::Previous), [format!("{modifier}-shift-backtick")]);
        for (index, number) in "1234567890".chars().enumerate() {
            assert_eq!(hub(SwitchHub::At(index)), [format!("{modifier}-{number}")]);
        }
        assert!(hub(SwitchHub::At(10)).is_empty());
        assert_eq!(shortcuts(&crate::NewWorkspace, None, cx), [if mac { "cmd-n" } else { "ctrl-n" }]);
        assert_eq!(shortcuts(&crate::SearchTranscripts, None, cx), [if mac { "cmd-shift-k" } else { "ctrl-shift-k" }]);
        let terminal = shortcuts(&crate::NewWorkspace, Some(terminal_view::KEY_CONTEXT), cx);
        if mac {
            assert!(terminal.is_empty());
        } else {
            assert_eq!(terminal, ["ctrl-shift-n"]);
        }
        let word = gpui_kit::component::input::SelectToPreviousWordStart;
        assert_eq!(
            shortcuts(&word, Some(client_transcript::KEY_CONTEXT), cx),
            [if mac { "alt-shift-left" } else { "ctrl-shift-left" }]
        );
        assert_eq!(shortcuts(&super::SEND, None, cx), ["enter"]);
        assert_eq!(shortcuts(&crate::NextChat, None, cx).len(), 2);
        assert!(super::primary(&crate::KeyboardShortcuts, cx).is_none());
    });
}

#[test]
fn search_understands_the_platforms_symbols_words_and_punctuation_without_matching_extra_modifiers() {
    let keys = ["cmd-f", "cmd-shift-f", "ctrl-shift-backtick", "alt-up", "ctrl--", "ctrl-+"];
    let sections = [Section {
        title: "Test",
        aliases: &[],
        icon: gpui_kit::assets::IconName::Search,
        note: None,
        rows: keys.map(|key| Entry { name: "Search".into(), keys: vec![key.to_owned()] }).into(),
    }];
    for (query, expected) in [
        ("⌘F", 0),
        ("Command+F", 0),
        ("⇧⌘F", 1),
        ("Shift-Cmd-F", 1),
        ("⌃⇧`", 2),
        ("Ctrl Shift Backtick", 2),
        ("Option-Up", 3),
        ("⌥↑", 3),
        ("Ctrl+-", 4),
        ("Ctrl++", 5),
    ] {
        let rows = results(&sections, query);
        assert!(matches!(rows.as_slice(),[Row::Heading(0), Row::Shortcut(0,i)] if *i == expected), "{query}");
    }
    assert!(results(&sections, "nowhere").is_empty());
}
