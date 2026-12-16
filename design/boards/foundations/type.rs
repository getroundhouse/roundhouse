// The Type foundation board: the principles, how a kind of text is built, and every kind as the app draws it. No size
// is written here. Every kind, Markdown's sizes and code's line spacings are drawn from `look` as the board is drawn,
// at a desk's sizes and a handheld's. Two principles are shown with gallery screens. The boxes the screens are cut to
// are written by hand, and no test checks them.

use board::prelude::*;

// Text as the app sets it, over a label that says what it shows.
fn sample(label: &str, shown: Part) -> Part {
    stack().gap(Space::XSmall).of([shown, text(label).canvas(Canvas::Label).ink(Color::text_muted())])
}

// Markdown's headings, inline code and the room the text sets, at the sizes of the reach they're drawn at.
fn markdown(_: Reach) -> Part {
    frame("markdown", values::markdown())
}

// Code at each line spacing, at the sizes of the reach it's drawn at.
fn code_lines(_: Reach) -> Part {
    frame("code-lines", values::code_lines())
}

// Every kind of text, at the sizes of the reach it's drawn at.
fn kinds(_: Reach) -> Part {
    frame("kinds", values::kinds_of_text())
}

pub fn r#type() -> Board {
    board("Type").status(Status::Ready).of([
        says("How Roundhouse sets text: the principles, how a kind of text is built, and every kind as this checkout draws it."),
        section("Principles").id("principles").of([stack().of([
            explained(
                "The system font, small but readable",
                "Body text is small enough to keep many agents in view, and still easy to read. Secondary text is muted, at the same size or one smaller.",
            ),
            explained(
                "Every kind of text has a name",
                "Text is set by a kind that says what it's for, so a size means the same everywhere. Two kinds can share a size today, like details and code, and change apart later.",
            ),
            explained(
                "Medium for emphasis, never bold",
                "The app's emphasis, such as a card's title, is medium. Emphasis someone wrote, such as bold in a reply, is semibold. Nothing is bold, which is too loud in a dense layout.",
            )
            .of([
                across().gap(Space::XXLarge).align(Align::Start).of([
                    sample("Regular", text("The plan is ready").typeset(Type::Body).ink(Color::text())),
                    sample("Medium", text("The plan is ready").typeset(Type::Body).emphasis(true).ink(Color::text())),
                ]),
                screen("cache-expiring").id("semibold").cut(306, 276, 580, 146),
            ]),
            explained(
                "A name only changes when it needs you",
                "In a list of names, such as workspaces or tabs, one is brighter only for something that needs you, such as an unread reply. What's selected shows by its background, so a change of weight always reads as news.",
            )
            .of([screen("cache-expiring").id("sidebar").cut(0, 252, 290, 290)]),
            explained("Letters as the font draws them", "macOS's font thickening is turned off, so a weight looks the same in every colour."),
            explained(
                "One baseline per line",
                "Text of different sizes or fonts on one line shares a baseline, as a sentence's words do. Icons stay centred, and so does text on a shape such as a button.",
            ),
        ])]),
        section("Emphasis in controls").id("surfaces").of([
            says("For review with Surfaces."),
            stack().of([
                explained(
                    "One point of emphasis per group",
                    "Give the main action medium weight at the size of the control. Keep the alternatives regular. A stronger fill needs no larger label. Hover, focus and press keep the same letter widths, so neighbours stay put.",
                ),
                explained(
                    "Reading and writing share a voice",
                    "A prompt, a reply and the text you are composing all use ordinary body text. Position and the ground behind the words tell you who wrote them. A label such as a line range is secondary text and can stand on its own.",
                ),
                explained(
                    "Keep hints separate from instructions",
                    "Faint is for hints you can do without. A shortcut, a filter value or a reason you cannot continue must still read on the surface behind it. Check the label with its icon and shortcut in the same state.",
                ),
            ]),
        ]),
        section("How a kind of text is built").id("built").of([
            says("A kind of text is a font, a size and a weight. Where it's used sets its line spacing."),
            stack().of([
                explained(
                    "Two fonts",
                    "The system font, and for code the platform's code font: Menlo on a Mac or an iPhone, Consolas on Windows and DejaVu Sans Mono on Linux.",
                )
                .of([across().gap(Space::XXLarge).align(Align::Start).of([
                    sample("The system font", text("The plan is ready").typeset(Type::Body).ink(Color::text())),
                    sample("The code font", text("cargo test -p hub").typeset(Type::Code).ink(Color::text())),
                ])]),
                explained(
                    "A rem for each reach",
                    "At a desk a rem is the web's, so the kit's spacing comes out as the web's does. On a handheld it's body text's size, so the kit's spacing grows with its text.",
                ),
                explained(
                    "Line spacing is set where text is used",
                    "As a multiple of the size, so it scales on a handheld. Where nothing sets it, lines are the golden ratio of the size apart. A key's label, body text on a handheld and code are the exceptions.",
                )
                .of([each(Reach::ALL).draws(code_lines)]),
                explained(
                    "Markdown's sizes are shares of the text",
                    "A reply's headings, inline code, and the room between its paragraphs and a list's items are shares of its text, so they keep their places at any size. Headings stand out by weight, at semibold.",
                )
                .of([each(Reach::ALL).draws(markdown)]),
            ]),
        ]),
        section("Every kind of text")
            .id("values")
            .of([stack().of([explained("Every kind, at each reach", "Each with its font, size and weight, at a desk's sizes and a handheld's.").of([each(Reach::ALL).draws(kinds)])])]),
    ])
}
