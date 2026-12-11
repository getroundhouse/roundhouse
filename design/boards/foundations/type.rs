// The Type foundation board: the principles, how a kind of text is built, and every kind as the app draws it. No size
// is written here. Every kind is drawn from `look` as the board is drawn, at a desk's sizes and a handheld's. Two
// principles are shown with gallery screens. The boxes the screens are cut to are written by hand, and no test checks
// them.

use board::prelude::*;

// A line of sample text over a muted label that says what it shows.
fn sample(label: &str, shown: Part) -> Part {
    stack().width(280).gap(Space::XSmall).of([shown, text(label).typeset(Type::Detail).ink(Color::text_muted())])
}

// Markdown's headings, inline code and the room the text sets, at the sizes of the reach they're drawn at.
fn markdown(_: Reach) -> Part {
    frame("markdown", values::markdown())
}

// Every kind of text, then code at each line spacing, drawn at a desk's sizes and at a handheld's.
fn every_kind(_: Reach) -> Part {
    stack().gap(Space::XXLarge).of([frame("kinds", values::kinds_of_text()), frame("code-lines", values::code_lines())])
}

pub fn r#type() -> Board {
    board("Type").status(Status::Ready).of([
        says("How Roundhouse sets text: the principles, how a kind of text is built, and every kind as this checkout draws it. There are no open questions."),
        section("Principles").id("principles").of([
            says("The principles all text follows."),
            stack().of([
                explained(
                    "The system font, small but readable",
                    "Body text is small enough to keep many agents in view and still easy to read. Secondary text is muted, at the same size or one size smaller.",
                ),
                explained(
                    "Medium for emphasis, never bold",
                    "The app's own emphasis, like a card's title, is medium weight. Emphasis someone wrote, like bold in a reply, is semibold. Nothing is bold, because bold is too loud in a dense layout.",
                )
                .of([screen("cache-expiring").id("semibold").cut(306, 276, 580, 146)]),
                explained("Letters as the font draws them", "macOS's font thickening is turned off, so a weight looks the same in every colour."),
                explained(
                    "A name only changes when it needs you",
                    "In a list of similar things, like workspaces or chat tabs, a name's colour and weight change only for something that needs you, such as an unread reply. The selected item is shown by its background or underline. Names are read side by side, so any change to one reads as news.",
                )
                .of([screen("cache-expiring").id("sidebar").cut(0, 252, 290, 290)]),
                explained(
                    "Every kind of text has a name",
                    "Text is set by a named kind that says what it's for, so a size means the same thing everywhere. Two kinds can be the same size today, like details and code, and still change separately later.",
                ),
                explained(
                    "A rem for each reach",
                    "At a desk a rem is the web's, so the kit's spacing comes out as the web's does. On a handheld a rem makes the kit's own text body text's size, so the kit's spacing in rems grows with its text.",
                ),
                explained(
                    "Body text on a handheld has its own lines",
                    "Every screen shares them. They're between the lines iOS gives body text and the golden ratio's, so a reply reads as a phone's own text does.",
                ),
                explained(
                    "Markdown's sizes are shares of the text",
                    "A reply's headings and inline code are sized as shares of the text they're in, so they keep their places at any size. Headings stand out by weight, at semibold. The room between paragraphs and between a list's items is set by the text too.",
                )
                .of([each(Reach::ALL).draws(markdown)]),
                explained(
                    "One baseline per line",
                    "Text of different sizes or fonts on one line shares a baseline, like the words of a sentence. Icons stay centred, and so does text on a shape such as a button.",
                ),
            ]),
        ]),
        section("How a kind of text is built").id("built").of([
            says("A kind of text is a font, a size and a weight. Where it's used decides its line spacing."),
            part("Two fonts").id("fonts").of([
                says("Everything is in the system font except code, which uses the platform's code font: Menlo on a Mac or an iPhone, Consolas on Windows and DejaVu Sans Mono on Linux."),
                across().align(Align::Start).gap(Space::XLarge).of([
                    sample("The system font", text("The plan is ready").typeset(Type::Body).ink(Color::text())),
                    sample("The code font", text("cargo test -p hub").typeset(Type::Code).ink(Color::text())),
                ]),
            ]),
            part("Three weights").id("weights").of([
                says("Regular, medium for the app's own emphasis, and semibold for emphasis someone wrote."),
                across().align(Align::Start).gap(Space::XLarge).of([
                    sample("Regular", text("The plan is ready").typeset(Type::Body).ink(Color::text())),
                    sample("Medium", text("The plan is ready").typeset(Type::Body).emphasis(true).ink(Color::text())),
                ]),
            ]),
            part("Line spacing").id("lines").of([says(
                "A kind of text doesn't set a line spacing. Each place sets it as a multiple of the text size, never in pixels, so it scales on a handheld. Where nothing sets it, lines are the golden ratio of the size apart. Three things are exceptions: a key's label, body text on a handheld, and code, whose spacing depends on where it's read.",
            )]),
        ]),
        section("Every kind of text").id("values").of([
            says("Every kind by name with its font, size and weight, and code at both of its line spacings. Each is shown at a desk's sizes and at a handheld's."),
            each(Reach::ALL).draws(every_kind),
        ]),
    ])
}
