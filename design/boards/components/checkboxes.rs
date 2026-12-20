// The check and the row holding it are separate cues.
use board::prelude::*;
use look::on_boards::Choice;

fn item(value: Variant<Choice>, size: RowSize, _: Reach) -> Part {
    stack().width(205).of([frame("row", look::on_boards::checkbox_row(value.value(), size))])
}

fn response(_: Combination) -> Part {
    stack().width(275).of([frame("response-row", look::on_boards::choice_values())])
}

pub fn checkboxes() -> Board {
    board("Checkboxes").status(Status::Ready).of([
        says("A check records one choice in a set. Keep the check neutral so the action that applies the choices can stand out in copper."),
        section("Picking several").id("rows").of([stack().of([
            explained(
                "Press anywhere in the row",
                "Give the whole row the hit area. Keep the square beside its name at the same size as the list gets roomier.",
            )
            .of([each(variants([Choice::Clear, Choice::Checked])).down(RowSize::ALL).again(Reach::ALL).draws(item)]),
            explained(
                "Show the check through a press",
                "The wash belongs to the row. The check stays visible when the pointer, a finger or keyboard focus reaches it.",
            )
            .of([each([Combination::COMPUTER, Combination::PHONE]).draws(response)]),
        ])]),
    ])
}
