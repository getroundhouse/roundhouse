// Work under the timer at the end of a chat.
use board::prelude::*;
use client_transcript::on_boards::Background;

fn chat(id: &'static str, width: u16, sample: Background) -> Part {
    stack()
        .width(width)
        .pad_x(Space::Small)
        .fill(Color::pane())
        .ink(Color::text())
        .of([frame(id, client_transcript::on_boards::background(sample))])
}

fn examples(width: u16) -> Part {
    stack().gap(Space::XXLarge).of([
        part("Nine follows, one failed check").of([chat("nine", width, Background::Nine)]),
        part("The same group, opened").of([chat("opened", width, Background::NineOpen)]),
        part("Four items").of([chat("four", width, Background::Four)]),
        part("One more follow starts").of([chat("five", width, Background::Five)]),
        part("All four kinds").of([chat("mixed", width, Background::Mixed)]),
        part("A command between two open groups").of([chat("branches", width, Background::TwoOpen)]),
        part("A long check name").of([chat("long", width, Background::LongCheck)]),
    ])
}

fn work(_: Combination, width: Width) -> Part {
    match width {
        Width::Compact => examples(362),
        Width::Regular | Width::Wide => examples(776),
    }
}

pub fn background_work() -> Board {
    board("Work at the end of a chat").status(Status::Ready).of([
        says("Keep the conversation in view when a chat has several kinds of work going on."),
        section("One limit under the timer").id("limit").of([
            says("Up to four items have a line each. With more, each kind with several gets one line. A single item keeps its line."),
            says("Click the count to open or close a group. The extra count at the end, such as +3, opens it too. Each PR chip opens that PR directly."),
            says("The closed group shows whole chips that fit on one line, with failed checks first. A long check name gives way to the word “failed” so the PR stays visible."),
            says("Opening a group keeps its icon and count and hides the preview. Indent the items as in a group of repeated tool calls. A faint line runs down from the icon and turns right at a square corner beside the last item."),
            says("Items keep their original order and their usual actions. Stop ends just that follow. A follow of a whole stack counts once."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                each([Combination::COMPUTER]).down([Width::Wide]).draws(work),
                each([Combination::PHONE]).down([Width::Compact]).draws(work),
            ]),
        ]),
    ])
}
