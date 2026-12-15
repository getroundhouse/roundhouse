// The same proposal in the desktop and phone galleries.

use board::prelude::*;

pub fn proposals() -> Board {
    board("Answering a proposal").status(Status::Ready).of([
        says("Choose an option, write your own answer or leave the question undecided. Send shares your answers and any note together."),
        section("Writing an answer").id("answers").of([
            says("A written answer counts toward the number of questions answered. A note applies to the whole proposal."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([screen("proposal-writing").id("writing"), screen("phone/proposal-writing").id("writing-phone")]),
        ]),
        section("After Send").id("after").of([
            says("The tab shows the reply you sent. The question keeps your answer or says Undecided. The note stays at the foot of the proposal."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([screen("proposal-written").id("written"), screen("phone/proposal-written").id("written-phone")]),
            says("You can send a note by itself, even with no questions answered."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([screen("proposal-note-only").id("note-only"), screen("phone/proposal-note-only").id("note-only-phone")]),
            says("To change an answer or decide something later, tell the agent in chat or ask for a revision. Closing the tab sends nothing."),
        ]),
    ])
}
