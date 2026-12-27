// The chat outline marks the milestones for navigating a long chat.
use board::prelude::*;
use client_transcript::on_boards::OutlineReading;

fn sample(reading: Variant<OutlineReading>) -> Part {
    stack()
        .pad(Space::Large)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame("sample", client_transcript::on_boards::outline_sample(reading.value()))])
}

pub fn outline() -> Board {
    board("Chat outline").status(Status::Ready).of([
        says("Mark the milestones that help navigate a long chat: your prompts, prompts from another chat, compactions, and retries that rebuild context. Follow news, agent switches, proposal responses and question replies stay out."),
        section("Prompts from another chat").id("from-chat").of([
            says("Mirror the chat itself: a solid 3 px tick for your prompt, a hollow 4 px tick for a prompt from another chat, and a dot for compactions and retries that rebuild context. In the list, keep both numbered and put From and the sending chat’s chip above the preview."),
            each(variants([OutlineReading::Yours, OutlineReading::FromChat])).draws(sample),
        ]),
    ])
}
