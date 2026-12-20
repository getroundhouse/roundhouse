// The shared appearance of a request or failure in the transcript.
use board::prelude::*;
use client_transcript::on_boards::Entry;
use client_ui::on_boards::{ImageChange, Reason};

fn family() -> Part {
    section("Five moments in one conversation").id("family").of([
        says("Use a small copper mark with 30% of the satin shading beside a request. An action that opens the plan has an outline. A failure keeps its red mark and offers Retry beside the heading."),
        across()
            .id("examples")
            .fill(Color::pane())
            .ink(Color::text())
            .pad(Space::XLarge)
            .gap(Space::XLarge)
            .align(Align::Start)
            .of([
                stack().id("requests").width(584).gap(Space::Large).of([
                    frame("question", client_transcript::on_boards::entry(Entry::Question)),
                    frame("run", client_transcript::on_boards::entry(Entry::Command)),
                    frame("plan", client_transcript::on_boards::entry(Entry::Plan)),
                ]),
                stack().id("context").width(584).gap(Space::Large).of([
                    frame("script", client_ui::on_boards::project_image_approval(ImageChange::Fix, Reason::InReview)),
                    frame("retry", client_transcript::on_boards::entry(Entry::Failure)),
                ]),
            ]),
    ])
}

pub fn transcript_cards() -> Board {
    board("Transcript cards").status(Status::Ready).of([
        says("Requests share an inset and a thin edge. A small copper icon marks what needs an answer, and one copper button gives the action to take here."),
        family(),
    ])
}
