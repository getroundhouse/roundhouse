// The same dialog layout the app draws, with a boxed field and the actions beside it.
use board::prelude::*;

fn example(width: DialogWidth) -> Part {
    across().of([frame("dialog", look::on_boards::dialog_sample(width))])
}

pub fn dialogs() -> Board {
    board("Dialogs").status(Status::Ready).of([
        says("A dialog asks one question. Put the words, any field and the answers on a single surface. Leave room around the group so the action is easy to find."),
        section("Three widths").id("widths").of([stack().of([
            explained(
                "Fit the contents",
                "A short question takes Small. One field takes Regular. Leave more room for a long question or a third answer. Keep Cancel before the final action.",
            )
            .of([each(DialogWidth::ALL).draws(example)]),
            explained(
                "Choose the safe default",
                "Enter confirms a rename. When quitting could lose work, Enter keeps the work and the red button requires a deliberate press. Escape cancels.",
            ),
        ])]),
    ])
}
