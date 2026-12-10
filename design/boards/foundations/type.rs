// The Type foundation board: the principles, how a kind of text is built, and every kind as the app draws it. No size
// is written here outside the Decided entries. Every kind is drawn from `look` as the board is drawn, at a desk's sizes
// and a handheld's, and the kinds are shown in use with one window and one iPhone screen. The Decided entries are written by hand and no test checks them.

use board::prelude::*;

// One principle: its name and the reason for it.
fn principle(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

// A line of sample text over a muted label that says what it shows.
fn sample(label: &str, shown: Part) -> Part {
    stack().width(280).gap(Space::XSmall).of([shown, text(label).typeset(Type::Detail).ink(Color::text_muted())])
}

pub fn r#type() -> Board {
    board("Type").of([
        says("How Roundhouse sets text: the principles, how a kind of text is built, and every kind as this checkout draws it. There are no open questions."),
        decided(
            "2026-11-26, #2895",
            "On a handheld, code lines are 19px apart in the chat, which is iOS's spacing at code's 14px. They're 22px apart where code is read line by line, which keeps the desk's 3px difference.",
        )
        .name("T1 · Code's line spacing on a handheld"),
        decided(
            "2026-11-26, #2904",
            "All body text on a handheld has lines 25px apart, set on the kind itself, like a key's. So the chat's prose, a tool call's line and every other screen share one spacing.",
        )
        .name("T2 · Body text's line spacing on a handheld"),
        decided(
            "2026-11-26, #2892",
            "The place where text is used sets its line spacing, as a multiple of the text size and never in pixels, so it scales on a handheld. Where nothing sets it, lines are the golden ratio of the size apart.",
        )
        .name("T3 · Who sets line spacing"),
        decided(
            "2026-11-26, #2900",
            "Markdown headings and inline code are sized as named multiples of the surrounding text: headings from 1.8 down to 13/15, and inline code at 0.875. A page title is still the largest kind the app has.",
        )
        .name("T5 · Markdown headings and inline code"),
        section("Principles").id("principles").of([
            says("The principles all text follows."),
            stack().of([
                principle(
                    "The system font, small but readable",
                    "Body text is small enough to keep many agents in view and still easy to read. Secondary text is muted, at the same size or one size smaller.",
                ),
                principle(
                    "Medium for emphasis, never bold",
                    "The app's own emphasis, like a card's title, is medium weight. Emphasis someone wrote, like bold in a reply, is semibold. Nothing is bold, because bold is too loud in a dense layout.",
                ),
                principle("Letters as the font draws them", "macOS's font thickening is turned off, so a weight looks the same in every colour."),
                principle(
                    "A name only changes when it needs you",
                    "In a list of similar things, like workspaces or chat tabs, a name's colour and weight change only for something that needs you, such as an unread reply. The selected item is shown by its background or underline. Names are read side by side, so any change to one reads as news.",
                ),
                principle(
                    "Every kind of text has a name",
                    "Text is set by a named kind that says what it's for, so a size means the same thing everywhere. Two kinds can be the same size today, like details and code, and still change separately later.",
                ),
                principle(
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
                says("Regular, medium for the app's own emphasis, and semibold for emphasis someone wrote. Semibold is in the reply under In use."),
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
            part("At a desk").id("desk-values").of([across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([frame("kinds", values::kinds_of_text()), frame("code-lines", values::code_lines())])]),
            part("On a handheld").id("handheld-values").of([across().align(Align::Start).gap(Space::XXLarge).of([
                frame("handheld-kinds", values::kinds_of_text()).handheld(),
                frame("handheld-code-lines", values::code_lines()).handheld(),
            ])]),
        ]),
        section("In use").id("use").of([
            says("The kinds of text in one window and on one iPhone screen."),
            part("At a desk").id("desk").of([
                says("A reply has body text, semibold for the agent's bold, inline code, a code block and a muted detail line under the turn. In the sidebar, only the workspace that needs you has a brighter name."),
                screen("cache-expiring").id("chat").window(),
            ]),
            part("On an iPhone").id("iphone").of([
                says("Every kind is a little larger on a handheld, in sizes that start from the sizes iOS uses. The workspace that needs you has the only brighter, heavier name."),
                screen("phone/workspaces").id("phone-workspaces"),
            ]),
        ]),
    ])
}
