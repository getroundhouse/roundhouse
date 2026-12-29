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

fn corrections() -> Part {
    section("A correction in the field").id("correction").of([
        says("Keep a short correction at the end of the field. Leave the focus edge alone and keep the rest of the form still."),
        across().gap(Space::XLarge).of([
            part("The name fits").width(364).of([frame("short", look::on_boards::name_taken("Standard"))]),
            part("At the beginning").width(364).of([frame("start", look::on_boards::scrolling_name(false))]),
            part("At the end").width(364).of([frame("end", look::on_boards::scrolling_name(true))]),
        ]),
        says("Reserve room for the correction as the value scrolls. Soften only the edge where text continues. Keep the caret and selection ends clear."),
        says("Put a longer explanation under the field. If the field already says what’s wrong, use the line below only for guidance that helps someone fix it."),
        across().align(Align::Start).gap(Space::XLarge).of([
            part("Help with a correction").width(364).of([frame("guidance", look::on_boards::explained_field())]),
            part("A change is required").width(364).of([frame("error", look::on_boards::invalid_field())]),
            part("You can continue").width(364).of([frame("warning", look::on_boards::field_warning())]),
        ]),
    ])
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
        corrections(),
        section("Where the edge belongs").id("kinds").of([stack().of([explained(
            "One frame per field",
            "A field on its own has a box. A bar that already frames its input takes a bare field. The caret alone shows where to type in that case.",
        )
        .of([each(FieldKind::ALL).down(ControlSize::ALL).again(Reach::ALL).draws(frame_for)])])]),
    ])
}
