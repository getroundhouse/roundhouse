// Revealing the events that belong to a chat, even after a restart.
use board::prelude::*;
use client_transcript::on_boards::DiagnosticView;

fn example(id: &'static str, view: DiagnosticView, width: u16) -> Part {
    stack().width(width).pad(Space::Large).of([frame(id, client_transcript::on_boards::diagnostics(view))])
}

fn expanded(id: &'static str, view: DiagnosticView, width: Width) -> Part {
    match width {
        Width::Wide | Width::Regular => example(id, view, 704),
        Width::Compact => example(id, view, 368),
    }
}

fn refusal(width: Width) -> Part {
    expanded("expanded", DiagnosticView::Evidence, width)
}

fn recovery(width: Width) -> Part {
    expanded("recovery", DiagnosticView::Reconnected, width)
}

pub fn chat_diagnostics() -> Board {
    board("Chat diagnostics").status(Status::Ready).of([
        says("See the evidence around a failure in the chat where it happened, even if the agent has since restarted."),
        section("Keep the same message in view").id("toggle").of([
            says("Cmd-Shift-D reveals diagnostics for this chat on this desktop. Press it again or choose Hide to return. On Windows and Linux use Ctrl-Shift-D."),
            says("Keep Diagnostics and Hide above the scrolling messages. Find skips diagnostic lines. Showing or hiding them keeps the selected match and the reader’s place."),
            says("Diagnostic events never start a turn or change what is unread."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Ordinary chat").of([example("off", DiagnosticView::Hidden, 576)]),
                part("Show diagnostics").of([example("on", DiagnosticView::Shown, 576)]),
            ]),
        ]),
        section("Open a line").id("inspect").of([
            says("A line gives the local time, what happened and one useful detail. Opening it shows the evidence and its source. The existing failure card keeps its Retry button."),
            says("The same reference identifies a fact for you and the investigating agent. Copy details includes the event number and safe fields, without the prompt or the credential."),
            says("The time of a refusal relative to the expiry is useful evidence. The cause still needs establishing."),
            says("Keep the event number, source and run together. Put each value next to its label and wrap the pair together. Leave the recording time on the line above."),
            each([Width::Regular, Width::Compact]).draws(refusal),
        ]),
        section("Recover after a disconnect").id("replay").of([
            says("Keep a timeline in one column at every width so you can scan the times from top to bottom. Give each attempt its own line."),
            says("Show a late report in recording order, with its delay. Missing information stays unknown."),
            each([Width::Regular, Width::Compact]).draws(recovery),
        ]),
    ])
}
