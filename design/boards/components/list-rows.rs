// Row mechanics live here. Collections shows how the same row works in a group.
use board::prelude::*;
use look::on_boards::RowState;

fn anatomy(_: Reach) -> Part {
    stack().width(256).gap(Space::Small).of([
        frame("name", look::list_row("name", RowSize::Regular).child("Personal")),
        frame("file", look::on_boards::row_sample(RowSize::Regular, RowState::Rest)),
        holder("detail", look::list_row("detail", RowSize::Regular).wraps().chosen(true)).of([stack().gap(Space::XSmall).of([
            text("Build Studio").typeset(Type::Body).ink(Color::text()),
            text("studio.example.org").typeset(Type::Detail).ink(Color::text_muted()),
        ])]),
    ])
}

fn sizes(_: Reach, size: RowSize) -> Part {
    stack().width(208).of([frame("height", look::on_boards::row_sample(size, RowState::Selected))])
}

fn state(value: Variant<RowState>, _: Combination) -> Part {
    stack().width(148).of([frame("file-state", look::on_boards::row_sample(RowSize::Regular, value.value()))])
}

fn choice(_: Combination) -> Part {
    stack().width(280).of([frame("choice", look::on_boards::choice_values())])
}

pub fn list_rows() -> Board {
    board("List rows").status(Status::Ready).of([
        says("Give each item a name and a predictable target. Use Collections to decide which facts line up, what the row does and which marks stay."),
        section("What fits in a row").id("anatomy").of([stack().of([
            explained(
                "Start with the name",
                "Use Body for the name. Add an icon when it helps identify the item. A second line in muted Detail can tell two similar names apart. Align multiline content to the top and let the row grow.",
            )
            .id("names")
            .of([each(Reach::ALL).draws(anatomy)]),
            explained(
                "Keep a clear right edge",
                "Put a comparable value or an action at the far end. Shorten long names in the middle when the ending matters. In Agents, a weekly balance pairs a bar with a percentage. Explain warnings on hover.",
            )
            .id("values")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("Agents design").of([frame("logins", client_ui::on_boards::login_rows(client_ui::on_boards::LoginSet::Ending, 1))]),
                part("With long names").of([frame("long", client_ui::on_boards::login_rows(client_ui::on_boards::LoginSet::LongNames, 3))]),
                part("Archive in the sidebar").of([scene("list-archive").cut(0, 212, 290, 372)]),
            ])]),
        ])]),
        section("Size and spacing").id("sizes").of([stack().of([
            explained(
                "Choose a size for the group",
                "Small fits a dense tree, Regular suits navigation and Large gives table rows room. The three heights are 28, 36 and 44 px at a desk and 36, 44 and 56 px on a handheld. Centre a single line vertically.",
            )
            .id("heights")
            .of([each(Reach::ALL).down(RowSize::ALL).draws(sizes)]),
            explained(
                "Indent only the contents",
                "Leave 8 px at each end and between items in Small and Regular rows. Large uses 12 px. In trees, move the icon and label together. The guides show depth while the full width stays clickable.",
            )
            .id("tree")
            .of([across().align(Align::Start).gap(Space::XLarge).of([
                part("All files").of([scene("list-file-hover").cut(0, 40, 432, 380)]),
                part("Changes").of([scene("list-change").cut(0, 40, 432, 548)]),
            ])]),
        ])]),
        section("Interaction states").id("states").of([stack().of([
            explained(
                "Pointer and keyboard",
                "Use the text colour over the surface at 6% for hover, 12% for a press and 9% for selection. A selected row keeps its fill under the pointer. Keyboard focus adds a fine line.",
            )
            .id("pointer")
            .of([
                each(variants([RowState::Rest, RowState::Hover, RowState::Pressed, RowState::Selected, RowState::Focus, RowState::Disabled]))
                    .down([Combination::COMPUTER])
                    .draws(state),
            ]),
            explained(
                "Touch",
                "Go straight to the pressed fill. On release, return to rest or keep the selection. Dim unavailable items and give them no response on either device.",
            )
            .id("touch")
            .of([each(variants([RowState::Rest, RowState::Pressed, RowState::Selected, RowState::Disabled]))
                .down([Combination::PHONE])
                .draws(state)]),
            explained(
                "Keep the choice visible",
                "The check records a choice. It survives a press and stays legible inside a focus outline. Someone can move focus to a different row without changing the choice.",
            )
            .id("checks")
            .of([each([Combination::COMPUTER, Combination::PHONE]).draws(choice)]),
        ])]),
    ])
}
