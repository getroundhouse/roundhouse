// The Space and shape foundation board: the principles, and every step of space, corner and size as the app draws it.
// Sizes are drawn from `look` as the board is drawn, at a desk's sizes and a handheld's, and two principles are shown
// with gallery screens. An option that changes a size is built in the `on_boards` of the crate it would join. Two
// things are written by hand, and no test checks them: a question's words, whose sizes are copied from its issue, and
// the boxes the screens are cut to.

use board::prelude::*;

// One principle: its name and the reason for it.
fn principle(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

// A principle with a picture of it under it, for one that can't be seen in the values.
fn shown(headline: &str, why: &str, picture: Part) -> Part {
    stack().gap(Space::Medium).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        across().gap(Space::Large).align(Align::Start).of([
            text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
            text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
        ]),
        picture,
    ])
}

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
        section("Principles").id("principles").of([
            says("The principles every space, corner and size follows."),
            stack().of([
                shown(
                    "Related things sit closer together",
                    "A project's row and its workspaces are closer to each other than to the next project. The space between things shows how they're grouped.",
                    screen("cache-expiring").id("sidebar").cut(0, 252, 290, 290),
                ),
                principle(
                    "Six steps of space",
                    "Every gap, padding and margin is one of six steps on a 4px grid, chosen by name. A new space is a choice among six.",
                ),
                principle(
                    "Not every length is a space",
                    "A length that lines something up, keeps clear of something the app doesn't lay out, or belongs to a drawing is set by its purpose, not by a step.",
                ),
                shown(
                    "Corners match what they're on",
                    "Controls have a control's corners and cards have a card's. A row inside a card has a smaller corner that fits inside the card's.",
                    screen("card-kinds").id("cards").cut(372, 150, 536, 340),
                ),
                principle(
                    "Sizes match where something sits",
                    "Controls, bars, rows and icons each come in a few sizes for the kind of place they're in, so the same kind of place looks the same everywhere.",
                ),
                principle(
                    "Larger for touch",
                    "On a handheld, controls, bars, rows and icons are larger so they can be touched. What has a fixed size, such as a chip, a key or a toggle, grows with the text it holds or sits beside. Spaces and corners stay the same. The one exception is spacing set by the text, such as between a reply's paragraphs, which grows with the text.",
                ),
            ]),
        ]),
        section("Every step, corner and size").id("values").of([
            says("Spaces, corners and lines are the same at a desk and on a handheld. Controls, icons, bars and rows are larger on a handheld, so each is shown at both."),
            across().align(Align::Start).gap(Space::XXLarge).of([
                part("Space").id("space").of([says("The six steps, by name."), frame("spaces", values::spaces())]),
                part("Corners").id("corners").of([says("Each corner, by what it's on."), frame("corner-values", values::corners())]),
            ]),
            part("Controls").id("controls").of([
                says("Each size of control, by where it sits, at a desk and then on a handheld."),
                each(Reach::ALL).draws(control_values),
            ]),
            part("Icons")
                .id("icons")
                .of([says("Each size of icon, by where it's drawn, at a desk and then on a handheld."), each(Reach::ALL).draws(icon_values)]),
            part("Bars and rows")
                .id("bars-and-rows")
                .of([says("Each height of bar and of row, at a desk and then on a handheld."), each(Reach::ALL).draws(heights)]),
            part("Lines").id("lines").of([says("Each way a line is drawn."), screen("lines").id("line-sheet")]),
        ]),
    ])
}
