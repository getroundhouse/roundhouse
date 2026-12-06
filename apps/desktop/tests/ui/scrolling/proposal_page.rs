//! What the proposal tab's page draws, and its list of parts.

use gpui_kit::{ElementId, TestAppContext, px};
use protocol::model::{ProposalOption, ProposalQuestion, Proposed};

use super::selecting::{painted, paragraphs, with_proposed};
use crate::support::Ui;

fn outline(part: u64) -> ElementId {
    ElementId::NamedInteger("proposal-outline".into(), part)
}

fn option(label: &str) -> ProposalOption {
    ProposalOption { label: label.into(), description: String::new(), body: format!("{label}, in full."), letter: None }
}

fn question(header: &str, options: [&str; 2]) -> ProposalQuestion {
    ProposalQuestion {
        header: header.into(),
        text: format!("{header}, how?"),
        details: String::new(),
        options: options.map(option).to_vec(),
        recommended: None,
    }
}

/// That each question's are indented under it is how the list is drawn, which a test can't read.
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "a-list-of-the-proposal-s-parts-runs-down-the-left-of-the-page-and-clicking-a-part-scrolls-the-page-to-it"
)]
#[gpui_kit::test]
fn clicking_each_part_of_the_list_brings_it_to_the_top_in_the_pages_order(cx: &mut TestAppContext) {
    let long = |label: &str| ProposalOption { body: paragraphs(label), ..option(label) };
    let asking = |header: &str, options: [&str; 2]| ProposalQuestion {
        options: options.map(long).to_vec(),
        ..question(header, options)
    };
    let questions = vec![asking("Holding", ["Signal", "Train"]), asking("Clearing", ["Guard", "Dispatch"])];
    let proposed = Proposed { title: "Holding a train".into(), context: paragraphs("Context"), questions };
    let (_fake, mut ui) = with_proposed(cx, proposed);
    ui.wait("the context", |ui| painted(ui, "Context 1.").is_some());
    let top = painted(&mut ui, "Context 1.").unwrap().top();

    let below_the_top = |ui: &mut Ui<'_>, words: &str| painted(ui, words).map(|bounds| bounds.top() - top);
    for (part, starts) in [(0, "Context 1."), (2, "Signal 1."), (3, "Train 1."), (5, "Guard 1."), (6, "Dispatch 1.")] {
        ui.click(outline(part));

        let at = below_the_top(&mut ui, starts);
        assert!(at.is_some_and(|at| at < px(80.)), "part {part}, {starts:?}, at the top: {at:?}");
    }
    // A question's words are drawn as plain text, which a test can't find, so its part is known by its first option
    // just under it, with the part before it scrolled away.
    for (part, under, before) in [(1, "Signal 1.", "Context 120."), (4, "Guard 1.", "Train 120.")] {
        ui.click(outline(part));

        let at = below_the_top(&mut ui, under);
        let before_shown = painted(&mut ui, before).is_some();
        assert!(at.is_some_and(|at| at < px(200.)) && !before_shown, "question {part}, over {under:?}: {at:?}");
    }
    assert!(!ui.has(outline(7)), "no recommendation, since the agent made none");
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "the-proposal-s-words-are-drawn-the-way-the-agent-s-replies-are-with-their-tables-and-code"
)]
#[spec_link::spec(
    "proposals.md",
    "a-proposal-has-a-title-its-context-and-one-to-four-questions-each-with-two-to-four-options"
)]
#[gpui_kit::test]
fn a_proposals_tables_and_code_are_drawn_on_its_page(cx: &mut TestAppContext) {
    let mut holding = question("Holding", ["The signal", "The train"]);
    holding.details = "| Kind | Cost |\n|---|---|\n| Signal | Low |".into();
    let context = "Where a hold lives.\n\n```rust\nlet held = true;\n```".into();

    let (_fake, mut ui) =
        with_proposed(cx, Proposed { title: "Holding a train".into(), context, questions: vec![holding] });

    ui.wait("the context", |ui| painted(ui, "Where a hold lives.").is_some());
    assert!(painted(&mut ui, "Signal").is_some(), "a cell of the table that compares the question's options");
    assert!(painted(&mut ui, "let held = true;").is_some(), "the code");
}
