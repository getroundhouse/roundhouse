// Fields at the sizes used in the find bar, Settings and dialogs.
use board::prelude::*;
use look::on_boards::FieldState;

fn field(size: ControlSize, state: Variant<FieldState>, _: Reach) -> Part {
    stack().width(208).of([frame("search", look::on_boards::field_sample(FieldKind::Boxed, size, state.value()))])
}

fn frame_for(kind: FieldKind, size: ControlSize, _: Reach) -> Part {
    stack().width(224).of([frame("empty", look::on_boards::field_sample(kind, size, FieldState::Empty))])
}

fn named(_: Reach) -> Part {
    stack().width(300).of([frame("name", look::on_boards::field_focus())])
}

pub fn fields() -> Board {
    board("Fields").status(Status::Ready).of([
        says("Keep the words centred with their selection and caret. When the field gets taller, put the extra room above and below the line."),
        section("Where you type").id("focus").of([stack().of([
            explained(
                "Keep the active field easy to find",
                "Use a soft copper edge around the focused field and full copper for the caret. The quieter edge below belongs to an idle field.",
            )
            .of([each(Reach::ALL).draws(named)]),
            explained(
                "Keep both ends clear",
                "Regular and Large leave Medium space at each end, 12 pixels at a desk. Small keeps its tighter spacing. A search icon shares the line with the words.",
            )
            .of([each(ControlSize::ALL)
                .down(variants([FieldState::Empty, FieldState::Filled, FieldState::Focus, FieldState::Disabled]))
                .again(Reach::ALL)
                .draws(field)]),
        ])]),
        section("Where the edge belongs").id("kinds").of([stack().of([explained(
            "One frame per field",
            "A field on its own has a box. A bar that already frames its input takes a bare field. The caret alone shows where to type in that case.",
        )
        .of([each(FieldKind::ALL).down(ControlSize::ALL).again(Reach::ALL).draws(frame_for)])])]),
    ])
}
