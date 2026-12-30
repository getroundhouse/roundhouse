use gpui_kit::assets::IconName;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    Bounds, Context, IntoElement, ParentElement as _, Pixels, Render, Styled as _, TestAppContext, Window, div, px,
};
use look::{Combination, DrawnFor as _, Width};

use super::call_line;
use super::parts::Part;
use super::two_rows::rows_of;

/// A proposal and a thinking highlight in a column as wide as a phone’s chat, drawn for each width.
struct ForEachWidth;

impl Render for ForEachWidth {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(Width::ALL.map(|width| {
            width.around(move |_, _| {
                let open = look::button("open", look::ButtonKind::Outlined, look::ControlSize::Small, "Open")
                    .icon(IconName::ArrowUpRight);
                let chip = look::chip(look::ChipKind::Proposal, look::ChipSize::Regular, "Holding a train for longer");
                let line = call_line(width.name(), IconName::Split, "Proposed")
                    .chip(chip)
                    .note("3 options · waiting for you")
                    .action(open);
                let highlight = call_line(format!("{}-highlight", width.name()), IconName::Brain, "Thinking")
                    .highlight(LONG.into());
                div().w(px(340.0)).child(line).child(highlight)
            })
        }))
    }
}

/// Where a line and its Open were drawn, and the right edge of its chip, which is the only fill raised off the pane.
struct Drawn {
    line: Bounds<Pixels>,
    open: Bounds<Pixels>,
    chip_ends: Option<Pixels>,
}

#[gpui_kit::test]
fn a_compact_line_has_what_follows_what_it_names_under_it_and_only_open_s_icon(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(Combination::PHONE, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        ForEachWidth
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let [compact, regular, wide] = cx.update(|window, cx| {
        let raised: gpui_kit::Background = look::colors(cx).raised.into();
        let scale = window.scale_factor();
        let chips: Vec<(Pixels, Pixels)> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == raised)
            .map(|quad| (px(quad.bounds.origin.y.0 / scale), px(quad.bounds.right().0 / scale)))
            .collect();
        Width::ALL.map(|width| {
            let line = window.find(width.name()).bounds();
            let highlight = window.find(format!("{}-highlight", width.name())).bounds();
            assert_eq!(
                highlight.size.height,
                window.find(Width::Regular.name()).bounds().size.height,
                "highlights stay on one row"
            );
            let open = window.within(width.name()).find("open").bounds();
            let chip = chips.iter().find(|(top, _)| line.top() <= *top && *top < line.bottom());
            Drawn { line, open, chip_ends: chip.map(|(_, ends)| *ends) }
        })
    });

    let row = regular.line.size.height;
    assert_eq!(wide.line.size.height, row, "a wider layout's line is one row");
    assert!(compact.line.size.height > row, "what it asks is on a row under the chip");
    assert_eq!(compact.open.size.width, compact.open.size.height, "Open is only its icon");
    assert!(wide.open.size.width > wide.open.size.height, "and has its word where there's room");
    let gives_way = compact.chip_ends.is_some_and(|ends| ends <= compact.open.left());
    assert!(gives_way, "the chip gives way rather than run under Open: {:?}", compact.chip_ends);
}

/// More than a phone's chat has room for.
const LONG: &str = "Typed 94110 into the Location field of the forecast window in Tides";

/// A long title alone on its line, and the same title with a command's pill after it, which stays on the title's row
/// at every width, in a column as wide as a phone's chat, drawn for each width.
struct LongTitles;

impl Render for LongTitles {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(Width::ALL.map(|width| {
            width.around(move |_, _| {
                let alone = call_line(format!("{}-alone", width.name()), IconName::AppWindow, LONG);
                let followed = call_line(format!("{}-followed", width.name()), IconName::AppWindow, LONG).pill("rg -n");
                div().w(px(340.0)).child(alone).child(followed)
            })
        }))
    }
}

#[gpui_kit::test]
fn a_title_alone_on_its_row_takes_the_row_and_one_with_something_after_it_leaves_room(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(Combination::PHONE, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        LongTitles
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    cx.update(|window, _| {
        for width in Width::ALL {
            let mut drawn = |which: &str| {
                let id = format!("{}-{which}", width.name());
                (window.find(id.clone()).bounds(), window.within(id).find("title").bounds())
            };
            let ((line, alone), (_, followed)) = (drawn("alone"), drawn("followed"));
            let most = line.size.width * 0.7;
            assert!(alone.size.width > most, "{}: alone, it takes the row: {alone:?} in {line:?}", width.name());
            assert!(followed.size.width < most, "{}: followed, it leaves room: {followed:?}", width.name());
        }
    });
}

/// What a line names stays together on a compact line's first row, and a note set apart from it starts the next row,
/// which needs no dot. On one row, it has its dot.
#[test]
fn a_compact_line_keeps_what_it_names_together_and_a_note_set_apart_starting_a_row_has_no_dot() {
    let chip = |number: &str| {
        Part::Chip(look::chip(look::ChipKind::PullRequest, look::ChipSize::Regular, number).into_any_element())
    };
    let stopped = || vec![chip("#6"), chip("#7"), Part::SetApart("by you".into())];

    let (first, under, attribution) = rows_of(stopped());
    assert!(attribution.is_none());

    assert!(matches!(first.as_slice(), [Part::Chip(_), Part::Chip(_)]), "both chips on the first row");
    let under: Vec<Option<String>> = under.iter().map(Part::noted).collect();
    assert_eq!(under, [Some("by you".to_string())]);
    let one_row: Vec<Option<String>> = stopped().iter().map(Part::noted).collect();
    assert_eq!(one_row.last(), Some(&Some("\u{b7}\u{a0}by you".to_string())));
}

#[test]
fn a_chat_answering_a_question_gets_its_own_row_even_when_its_chip_is_the_only_one() {
    let chip = look::chip(look::ChipKind::WorkspaceOrChat, look::ChipSize::Regular, "Fix CI");
    let parts =
        vec![Part::Summary("Yes".into()), Part::SetApart("answered by".into()), Part::Chip(chip.into_any_element())];
    let (first, under, attribution) = rows_of(parts);

    assert!(first.is_empty(), "the question has the first row to itself");
    assert!(matches!(under.as_slice(), [Part::Summary(_)]));
    assert!(matches!(attribution.as_deref(), Some([Part::SetApart(_), Part::Chip(_)])));
}

struct WithBrokenLink(std::rc::Rc<std::cell::Cell<bool>>);

impl Render for WithBrokenLink {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let clicked = self.0.clone();
        let chat = look::chip(look::ChipKind::WorkspaceOrChat, look::ChipSize::Regular, "Chat")
            .unresolved("missing-chat".into(), "This chat is no longer available");
        call_line("message", IconName::MessagesSquare, "Message").chip(chat).on_toggle(move |_| clicked.set(true))
    }
}

#[gpui_kit::test]
fn a_broken_link_leaves_the_call_closed(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| look::apply(Combination::COMPUTER, cx));
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        WithBrokenLink(clicked.clone())
    });
    cx.update(|window, cx| window.click("missing-chat", cx));
    assert!(!clicked.get());
    cx.update(|window, cx| window.click("message", cx));
    assert!(clicked.get(), "the rest of the line still opens the call");
}
