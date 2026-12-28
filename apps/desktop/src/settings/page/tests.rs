use std::rc::Rc;

use client_core::records::Snapshot;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::{AppContext as _, TestAppContext};

use super::{Body, Control, ModelPage, OfHub, Page, PageId, Section, Setting, found, shown};
use crate::tool_sign_in::ToolSigningIn;

fn setting(name: &'static str, does: &'static str) -> Setting {
    let control = Control::Switch { is_on: Box::new(|_| Some(false)), set: Rc::new(|_, _| {}) };
    Setting { name, does, control, status_box: None }
}

/// A page made up for a test. Only `shown` tells pages apart by their ID, and there's one page to tell apart.
fn page(name: &'static str, settings: Vec<Setting>) -> Page {
    Page { id: PageId::General, name: name.into(), icon: Lucide::Settings2, body: Body::settings(settings) }
}

fn own(name: &'static str, about: &'static str) -> Page {
    let draw = Box::new(|_: &_| unreachable!("a search doesn't draw a page"));
    Page { id: PageId::Agents, name: name.into(), icon: Lucide::Bot, body: Body::Own { about, draw } }
}

fn all() -> Vec<Section> {
    let general = page("General", vec![setting("Dark", "Darker colours."), setting("Awake", "Never sleep.")]);
    let sounds = page("Sounds", vec![setting("Chime", "A sound when an agent is done.")]);
    let git = page("Git", vec![setting("Prune", "Remove old branches.")]);
    let keys = own("Keys", "The logins agents run under, from a token.");
    vec![
        Section { heading: "Personal", pages: vec![general, sounds] },
        Section { heading: "Project", pages: vec![git, keys] },
    ]
}

fn left(sections: &[Section]) -> Vec<String> {
    let mut lines = Vec::new();
    for section in sections {
        lines.push(section.heading.to_string());
        for page in &section.pages {
            lines.push(format!("{} / {}", section.heading, page.name));
            let Body::Settings { settings, .. } = &page.body else { continue };
            lines.extend(
                settings.iter().map(|setting| format!("{} / {} / {}", section.heading, page.name, setting.name)),
            );
        }
    }
    lines
}

#[test]
fn nothing_typed_leaves_everything() {
    assert_eq!(left(&found(all(), "")), left(&all()));
    assert_eq!(left(&found(all(), "  ")), left(&all()));
}

#[test]
fn a_search_leaves_what_matches_by_name_or_by_what_it_does_in_any_case() {
    assert_eq!(left(&found(all(), "dark")), ["Personal", "Personal / General", "Personal / General / Dark"]);
    assert_eq!(
        left(&found(all(), "AGENT ")),
        ["Personal", "Personal / Sounds", "Personal / Sounds / Chime", "Project", "Project / Keys"]
    );
}

#[test]
fn a_page_that_draws_itself_is_found_whole_by_its_name_or_what_its_about() {
    assert_eq!(left(&found(all(), "keys")), ["Project", "Project / Keys"]);
    assert_eq!(left(&found(all(), "Token")), ["Project", "Project / Keys"]);
    assert_eq!(
        left(&found(all(), "prune")),
        ["Project", "Project / Git", "Project / Git / Prune"],
        "and not by another's"
    );
}

#[test]
fn a_page_or_heading_with_nothing_left_goes() {
    assert_eq!(left(&found(all(), "branches")), ["Project", "Project / Git", "Project / Git / Prune"]);
    assert!(found(all(), "nothing like it").is_empty());
}

fn real(cx: &mut TestAppContext) -> Vec<Section> {
    let tool_sign_in = cx.new(|_| ToolSigningIn::default());
    let hub = OfHub {
        opened: std::rc::Rc::new(|_, _, _| {}),
        manage: std::rc::Rc::new(|_, _, _| {}),
        records: Snapshot::default(),
        asking: None,
        releases: super::Releases {
            app: "1.0.0",
            local_start: None,
            hub_version: None,
            service: None,
            restart: Rc::new(|_, _| {}),
            update: Rc::new(|_| {}),
        },
        tool_sign_in,
    };
    super::sections(&hub, None, None, None, None)
}

#[gpui_kit::test]
fn agents_and_models_are_found_by_what_someone_would_look_for_them_by(cx: &mut TestAppContext) {
    let mut pages_for = |search| -> Vec<PageId> {
        found(real(cx), search).iter().flat_map(|section| &section.pages).map(|page| page.id.clone()).collect()
    };
    for search in [
        "agents",
        "accounts",
        "login",
        "token",
        "Connect",
        "renew",
        "disconnect",
        "Codex",
        "ChatGPT",
        "Claude Code",
        "usage credits",
    ] {
        let pages = pages_for(search);
        assert!(pages.contains(&PageId::Agents), "{search} doesn't find it, only {pages:?}");
    }
    let models = PageId::Models(ModelPage::All);
    for search in ["Models", "intelligence levels", "default model", "model speeds", "effort"] {
        assert_eq!(pages_for(search), std::slice::from_ref(&models), "{search}");
    }
    let pages = pages_for("sound");
    assert!(!pages.contains(&PageId::Agents) && !pages.contains(&models));
}

#[gpui_kit::test]
fn the_page_chosen_shows_or_the_first_with_none_chosen_or_none_with_nothing_left_by_the_search(
    cx: &mut TestAppContext,
) {
    let first = real(cx)[0].pages[0].id.clone();
    let cases = [
        ("the page chosen", real(cx), Some(PageId::Agents), Some(PageId::Agents)),
        (
            "Models opened from a chat",
            real(cx),
            Some(PageId::Models(ModelPage::Chat("chat".into(), None))),
            Some(PageId::Models(ModelPage::All)),
        ),
        ("nothing chosen", real(cx), None, Some(first)),
        ("nothing left by the search", found(real(cx), "nothing like it"), Some(PageId::General), None),
    ];

    for (name, sections, chosen, want) in cases {
        assert_eq!(shown(&sections, chosen).map(|page| page.id.clone()), want, "{name}");
    }
}

fn names_on(page: &PageId, cx: &mut TestAppContext) -> Vec<&'static str> {
    let sections = real(cx);
    let page = sections.iter().flat_map(|section| &section.pages).find(|shown| &shown.id == page);
    match page.map(|page| &page.body) {
        Some(Body::Settings { settings, .. }) => settings.iter().map(|setting| setting.name).collect(),
        Some(Body::Own { .. }) | None => Vec::new(),
    }
}

/// Speech only where this platform speaks.
#[gpui_kit::test]
fn dictation_and_speech_are_on_voice_after_general(cx: &mut TestAppContext) {
    let pages: Vec<PageId> = real(cx).iter().flat_map(|section| &section.pages).map(|page| page.id.clone()).collect();
    assert_eq!(pages[..2], [PageId::General, PageId::Voice]);
    let voice = names_on(&PageId::Voice, cx);
    assert_eq!(voice.first(), Some(&"Dictation"));
    let speech = voice.iter().filter(|name| name.starts_with("Speech"));
    let expected: &[&str] = if conversation::SPEAKS { &["Speech", "Speech speed"] } else { &[] };
    assert_eq!(speech.copied().collect::<Vec<_>>(), expected);
    assert_eq!(voice.last() == Some(&"Speech speed"), conversation::SPEAKS, "speech comes last: {voice:?}");
    assert!(voice.contains(&"Dictation language"), "{voice:?}");
    let general = names_on(&PageId::General, cx);
    assert!(general.iter().all(|name| !name.contains("Dictation") && !name.contains("Speech")), "{general:?}");
}
