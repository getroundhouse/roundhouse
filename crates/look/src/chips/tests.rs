use gpui_kit::{
    Context, IntoElement, ParentElement as _, Pixels, Render, Styled as _, TestAppContext, Window, div, px,
};

use super::{ChipKind, ChipSize, IssueState, PullRequestState, chip};
use crate::{Combination, Signal, Work, spec_table};

#[test]
fn the_specs_table_has_every_kind_of_chip_in_order() {
    let table: Vec<[String; 1]> = spec_table::rows("**Every kind of chip, by its name.**");

    let kinds: Vec<[String; 1]> = ChipKind::ALL.iter().map(|kind| kind.written()).collect();
    assert_eq!(table, kinds, "docs/spec/components.md's table of kinds of chip, against crates/look/src/chips");
}

#[test]
fn the_specs_table_has_every_size_of_chip_in_order() {
    let table: Vec<[String; 5]> = spec_table::rows("**Every size of a chip, by its name.**");

    let sizes: Vec<[String; 5]> = ChipSize::ALL.iter().map(|size| size.written()).collect();
    assert_eq!(table, sizes, "docs/spec/components.md's table of a chip's sizes, against crates/look/src/chips");
}

#[test]
fn the_specs_tables_have_every_state_of_an_issue_and_a_pull_request_in_order() {
    let issues: Vec<[String; 3]> = spec_table::rows("**Every state of an issue's chip, by its name.**");
    let pull_requests: Vec<[String; 3]> = spec_table::rows("**Every state of a pull request's chip, by its name.**");

    let issue_states: Vec<[String; 3]> = IssueState::ALL.iter().map(|state| state.written()).collect();
    let pull_request_states: Vec<[String; 3]> = PullRequestState::ALL.iter().map(|state| state.written()).collect();
    assert_eq!(
        issues, issue_states,
        "docs/spec/components.md's table of an issue's states, against crates/look/src/chips"
    );
    assert_eq!(
        pull_requests, pull_request_states,
        "docs/spec/components.md's table of a pull request's states, against crates/look/src/chips"
    );
}

#[test]
fn a_chip_shows_a_paths_last_part() {
    assert_eq!(chip(ChipKind::File, ChipSize::Regular, "crates/protocol/src/model.rs").name(), "model.rs");
    assert_eq!(chip(ChipKind::Folder, ChipSize::Regular, "crates/protocol/").name(), "protocol");
    assert_eq!(chip(ChipKind::File, ChipSize::Regular, "README.md").name(), "README.md");
    assert_eq!(chip(ChipKind::File, ChipSize::Small, "docs/guide.md").label("the guide").name(), "the guide");
    assert_eq!(
        chip(ChipKind::Subagent, ChipSize::Regular, "Find every tooltip / in look").name(),
        "Find every tooltip / in look"
    );
}

#[test]
fn a_chips_lines_are_written_as_a_place_in_a_file() {
    let file = || chip(ChipKind::File, ChipSize::Regular, "model.rs");

    assert_eq!(file().lines(12, Some(40)).lines_written().as_deref(), Some(":12\u{2013}40"));
    assert_eq!(file().lines(12, Some(12)).lines_written().as_deref(), Some(":12"));
    assert_eq!(file().lines(12, None).lines_written().as_deref(), Some(":12\u{2013}"));
    assert_eq!(file().lines_written(), None);
}

#[test]
fn a_chip_says_what_it_cant_be_drawn_with() {
    let small = chip(ChipKind::File, ChipSize::Small, "src/model.rs");
    let issue = chip(ChipKind::Issue, ChipSize::Regular, "#1021");

    assert_eq!(small.fault(), None);
    assert_eq!(issue.fault(), None);
    assert_eq!(chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(IssueState::Open).fault(), None);
    assert!(chip(ChipKind::File, ChipSize::Small, "src/model.rs").lines(12, None).fault().is_some());
    assert!(chip(ChipKind::File, ChipSize::Small, "src/model.rs").changed(12, 3).fault().is_some());
    assert!(chip(ChipKind::File, ChipSize::Small, "src/model.rs").on_remove("remove", |_, _, _| {}).fault().is_some());
    assert!(issue.state(PullRequestState::Open).fault().is_some());
    assert!(small.state(IssueState::Open).fault().is_some());
    let doing = |kind| chip(kind, ChipSize::Regular, "Move the parsers").doing(Signal::Working, Work::Open);
    assert_eq!(doing(ChipKind::WorkspaceOrChat).fault(), None);
    assert!(doing(ChipKind::Subagent).fault().is_some(), "only a workspace's or a chat's agents are doing anything");
}

const TOO_NARROW: f32 = 120.0;

/// A long chip in a line too narrow for it, which gives way, and under it one that doesn't.
struct TooNarrow;

impl Render for TooNarrow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let long = || chip(ChipKind::Subagent, ChipSize::Regular, "Find every place that checks for a stop signal");
        let line = |chip| div().flex().w(px(TOO_NARROW)).child(chip);
        div().child(line(long().gives_way())).child(line(long()))
    }
}

#[gpui_kit::test]
fn a_chip_that_gives_way_cuts_off_its_name_to_fit_its_line(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::apply(Combination::COMPUTER, cx));
    let (_, cx) = cx.add_window_view(|window, cx| {
        Combination::give_the_apps_to(window, cx);
        TooNarrow
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));

    // A fill is painted in several pieces, each as wide as the chip.
    let mut widths: Vec<Pixels> = cx.update(|window, cx| {
        let fill: gpui_kit::Background = crate::colors::colors(cx).raised.into();
        let chips = window.painted_quads().into_iter().filter(|quad| quad.background == fill);
        chips.map(|quad| px(quad.bounds.size.width.0 / window.scale_factor())).collect()
    });
    widths.dedup();

    assert_eq!(widths.len(), 2, "{widths:?}");
    assert!(widths[0] <= px(TOO_NARROW), "it gives way: {widths:?}");
    assert!(widths[1] > px(TOO_NARROW), "one that doesn't keeps its name whole: {widths:?}");
}
