// The Space and shape foundation board: the principles, and every step of space, corner and size as the app draws it.
// Sizes are drawn from `look` as the board is drawn, at a desk's sizes and a handheld's, and three principles are shown
// with two app scenes and the components that draw the lines.

use board::prelude::*;

// The values below, each drawn at a desk's sizes and at a handheld's.
fn control_values(_: Reach) -> Part {
    frame("control-values", values::controls())
}

fn icon_values(_: Reach) -> Part {
    frame("icon-values", values::icons())
}

fn heights(_: Reach) -> Part {
    frame("heights", values::heights())
}

pub fn space_and_shape() -> Board {
    board("Space and shape").status(Status::Ready).of([
        says("How Roundhouse spaces and sizes things: the principles, and every step of space, corner and size as this checkout draws it."),
        section("Principles").id("principles").of([stack().of([
            explained(
                "Related things sit closer together",
                "A project's row and its workspaces are closer to each other than to the next project, so space shows what goes together.",
            )
            .of([scene("cache-expiring").id("sidebar").cut(0, 252, 290, 290)]),
            explained("Six steps of space", "Every gap, padding and margin is one of six steps on a 4px grid, chosen by name."),
            explained(
                "Not every length is a space",
                "A length that lines something up, keeps clear of what the app doesn't lay out, or belongs to a drawing is set by what it's for.",
            ),
            explained(
                "Corners match what they're on",
                "A control has a control's corners and a card a card's, and a row inside a card a smaller one that fits. Each is named for what it's on, so two that match today can change apart.",
            )
            .of([scene("phone/questions-further-up").id("card").cut(16, 164, 370, 358)]),
            explained(
                "Edges are drawn inside",
                "So the room inside starts inside the edge. A line on one side only, such as a quote's rule, the line under the showing tab or the bar beside a changed line, is twice an edge's width.",
            )
            .of([stack().id("edges").width(420).gap(Space::XLarge).pad(Space::Large).of([
                frame(
                    "context",
                    look::card(CardKind::Over, CardWidth::Fills).heading(look::card_heading("Context")).rule().child("42% of 200k tokens"),
                ),
                frame("stopped", look::card(CardKind::Stopped, CardWidth::Fills).child("The request failed").rule().child("Tried 3 times")),
                frame("compacted", look::line().middle("Compacted")),
            ])]),
            explained(
                "Sizes match where something sits",
                "Controls, bars, rows and icons come in a few sizes, by the kind of place they're in, so the same kind of place looks the same everywhere. An icon at the start of a row, a tab, a bar, a card or a call's line, saying what it is, is large, as big as a status mark beside text.",
            ),
            explained(
                "Larger for touch",
                "On a handheld, controls, bars, rows and icons are larger, to be touched, and what has a fixed size, such as a chip, a key or a toggle, grows with its text. Spaces and corners stay the same, except spacing set by the text, such as between a reply's paragraphs.",
            ),
        ])]),
        section("Groups and boundaries").id("surfaces").of([
            says("For review with Surfaces."),
            stack().of([
                explained(
                    "Group by the gap",
                    "In a bar, use XSmall between related filters, Medium between groups and Large at the sides. Give the search field and the main action the same height. Align the tools between them by their centres. A single rule can separate the bar from the rows.",
                ),
                explained(
                    "The outer shape belongs to the whole",
                    "A prompt or a panel takes Card corners. A button or a field inside takes Control. When a field and its actions belong to one composer, one edge encloses them. Separate the parts with space first, then a rule if the boundary would be hard to see.",
                ),
                explained(
                    "An edge takes no extra room on press",
                    "Hold the outer size, the padding and the centre of the label steady. A fine line follows the inside of the corner. A second line along the bottom would suggest a moving key.",
                ),
            ]),
        ]),
        section("Every step, corner and size").id("values").of([stack().of([
            explained("Every space, by name", "Each as the room between two squares, the same at every reach.").of([frame("spaces", values::spaces())]),
            explained("Every corner, by what it's on", "The same at every reach.").of([frame("corner-values", values::corners())]),
            explained(
                "Every control, by where it sits",
                "Each with its height, the room beside its words and its kind of text, at a desk and on a handheld.",
            )
            .of([each(Reach::ALL).draws(control_values)]),
            explained("Every icon, by where it's drawn", "Each alone, then beside the text it's set with, at a desk and on a handheld.").of([each(Reach::ALL).draws(icon_values)]),
            explained("Every bar and row", "A band of each height with a button in it, at a desk and on a handheld.").of([each(Reach::ALL).draws(heights)]),
        ])]),
    ])
}
