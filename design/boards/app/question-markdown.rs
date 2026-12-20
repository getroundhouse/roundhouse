// Markdown goes between the question and its choices.
use board::prelude::*;
use client_transcript::on_boards::QuestionMarkdown;

fn card_sample(id: &str, width: u16, example: QuestionMarkdown) -> Part {
    stack()
        .width(width)
        .pad(Space::Medium)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame(id, client_transcript::on_boards::markdown_question(id, example))])
}

fn phone(_: Combination, _: Width) -> Part {
    across().id("phone-cards").align(Align::Start).gap(Space::XLarge).of([
        part("A quote above numbered choices").of([card_sample("phone-command", 402, QuestionMarkdown::Command)]),
        part("A table that fits").of([card_sample("phone-table", 402, QuestionMarkdown::Table)]),
        part("A table that scrolls").of([card_sample("phone-wide-table", 402, QuestionMarkdown::WideTable)]),
    ])
}

pub fn question_markdown() -> Board {
    board("Markdown in question cards").status(Status::ReadyForReview).of([
        says("Show the question first, then its context with the same Markdown and links as a reply. Number the choices for a single answer and use checkboxes when you can pick several."),
        decided(
            "2026-12-20",
            "A · Keep the usual spacing and controls. They keep the card simple even when the context ends in a quote.",
        )
        .name("Q1 · Where choices start"),
        decided(
            "2026-12-20",
            "Wrap prose and keep each column wide enough for its widest chip. If the columns still need more room, scroll just the table sideways on any client.",
        )
        .name("Q2 · Wide tables"),
        section("Desktop").id("desktop").of([grid(2).id("desktop-cards").align(Align::Start).gap(Space::XLarge).of([
            part("A short paragraph with chips").of([card_sample("paragraph", 620, QuestionMarkdown::Paragraph)]),
            part("A list with links and emphasis").of([card_sample("list", 620, QuestionMarkdown::List)]),
            part("A heading, command and quotation").of([card_sample("command", 620, QuestionMarkdown::Command)]),
            part("A table with a file chip").of([card_sample("table", 620, QuestionMarkdown::Table)]),
        ])]),
        section("Phone").id("phone").of([
            says("Compact windows use less padding inside cells. Swiping across a wide table leaves the question and choices in place."),
            each([Combination::PHONE]).down([Width::Compact]).draws(phone),
        ]),
    ])
}
