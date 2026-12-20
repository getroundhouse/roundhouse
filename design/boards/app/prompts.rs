// Your words keep their place in the conversation when the prompt wraps.
use board::prelude::*;

fn conversation(width: u16) -> Part {
    stack().width(width).pad_x(Space::Small).fill(Color::pane()).ink(Color::text()).gap(Space::Large).of([
        frame("start", client_transcript::on_boards::yours("Check the image build.")),
        frame("read", client_transcript::call_line("read", Lucide::FileText, "Read the build log")),
        frame(
            "detail",
            client_transcript::on_boards::yours("Can you make the smallest fix that works for both repositories? Keep the current compiler version if possible."),
        ),
        frame("plan", client_transcript::on_boards::entry(client_transcript::on_boards::Entry::Plan)),
    ])
}

fn column(reach: Reach) -> Part {
    match reach {
        Reach::Desk => conversation(576),
        Reach::Handheld => conversation(351),
    }
}

pub fn prompts() -> Board {
    board("Your prompts").status(Status::Ready).of([
        says("A little warmth lets you scan back to what you asked. Keep the writing at the same weight as the reply."),
        section("In the conversation").id("conversation").of([stack().of([
            explained(
                "Let the words set the width",
                "A short prompt stays short. Longer requests wrap before they reach the far edge of the chat. Keep the right edges together.",
            )
            .of([each(Reach::ALL).draws(column)]),
            explained(
                "Leave the strongest cue for the next step",
                "Use the card corner and a trace of copper for your words. A plan keeps a neutral inset, with its icon and Review plan link close to the text.",
            ),
        ])]),
    ])
}
