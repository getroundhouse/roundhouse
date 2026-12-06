//! What the proposal tab's page draws, and its outline.

use gpui_kit::{ElementId, TestAppContext};
use protocol::model::{ProposalOption, ProposalQuestion, Proposed};

use super::selecting::{painted, paragraphs, with_a_proposal, with_proposed};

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

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "an-outline-of-the-proposal-s-parts-runs-down-the-left-of-the-page-and-pressing-a-part-scrolls-the-page-to-it"
)]
#[gpui_kit::test]
fn pressing_a_part_of_the_outline_scrolls_the_page_to_it(cx: &mut TestAppContext) {
    let questions = vec![question("Holding", ["The signal", "The train"])];
    let proposed = Proposed { title: "Holding a train".into(), context: paragraphs("Context"), questions };
    let (_fake, mut ui) = with_proposed(cx, proposed);
    ui.wait("the context", |ui| painted(ui, "Context 1.").is_some());
    let first_option_shown = painted(&mut ui, "The signal, in full.").is_some();

    // The context, the question, then its first option.
    ui.click(outline(2));

    assert!(!first_option_shown, "the context is longer than a screen");
    assert!(painted(&mut ui, "The signal, in full.").is_some(), "the first option's card, in view");
    assert!(painted(&mut ui, "Context 1.").is_none(), "with the context scrolled away");
}

/// That each question's are set in under it is the outline's drawing, which a test can't read.
#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "an-outline-of-the-proposal-s-parts-runs-down-the-left-of-the-page-and-pressing-a-part-scrolls-the-page-to-it"
)]
#[gpui_kit::test]
fn with_several_questions_the_outline_has_each_question_and_its_options(cx: &mut TestAppContext) {
    let questions =
        vec![question("Holding", ["The signal", "The train"]), question("Clearing", ["The guard", "Dispatch"])];

    let (_fake, mut ui) =
        with_proposed(cx, Proposed { title: "Holding a train".into(), context: "Why.".into(), questions });

    // The context, then each question and its two options.
    ui.wait("the outline", |ui| ui.has(outline(6)));
    assert!(!ui.has(outline(7)), "no recommendation, since the agent made none");
}

#[spec_link::spec(
    "proposals/the-proposal-tab.md",
    "what-the-agent-wrote-is-drawn-as-a-reply-in-the-chat-is-with-its-tables-and-code-and-you-can-select-and-copy-it"
)]
#[gpui_kit::test]
fn a_proposals_tables_and_code_are_drawn_on_its_page(cx: &mut TestAppContext) {
    let context =
        "Where a hold lives.\n\n| Kind | Cost |\n|---|---|\n| Signal | Low |\n\n```rust\nlet held = true;\n```";

    let (_fake, mut ui) = with_a_proposal(cx, context);

    ui.wait("the context", |ui| painted(ui, "Where a hold lives.").is_some());
    assert!(painted(&mut ui, "Signal").is_some(), "a cell of the table");
    assert!(painted(&mut ui, "let held = true;").is_some(), "the code");
}
