// A switch chooses one view at a time.
use board::prelude::*;
use look::on_boards::Segment;

fn views(kind: SwitchKind, chosen: Variant<Segment>, _: Reach) -> Part {
    stack().align(Align::Start).gap(Space::Medium).of([
        frame("words", look::on_boards::switch_sample(kind, chosen.value(), false)),
        frame("icons", look::on_boards::switch_sample(kind, chosen.value(), true)),
    ])
}

pub fn switches() -> Board {
    board("Switches").status(Status::Ready).of([
        says("A switch chooses one of a few views. Give the current segment a neutral wash so the action beside it still leads."),
        section("Where the segments sit").id("segments").of([stack().of([explained(
            "One choice, two settings",
            "Put small segments on a track in a busy bar. Use regular segments directly on a panel. Keep the label and icon in place as the choice moves.",
        )
        .of([each(SwitchKind::ALL).down(variants([Segment::First, Segment::Second])).again(Reach::ALL).draws(views)])])]),
    ])
}
