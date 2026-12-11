// The Space and shape foundation board: what's decided, the principles, and every step of space, corner and size as
// the app draws it. Sizes are drawn from `look` as the board is drawn, at a desk's sizes and a handheld's, and
// they're shown in use with gallery screens. An option that changes a size is built in the `on_boards` of the crate it
// would join. Three things are written by hand, and no test checks them: a question's words, whose sizes are copied
// from its issue, the Decided entries, and the box one screen is cut to.

use board::prelude::*;

// One principle: its name and the reason for it.
fn principle(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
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
    board("Space and shape").of([
        says("How Roundhouse spaces and sizes things: the principles, and every step of space, corner and size as this checkout draws it."),
        decided(
            "2026-11-27, #2926",
            "A control's padding at its ends is the same on a handheld as at a desk: 8, 12 and 16px for the three sizes, each a step of space. So space is the same at both.",
        )
        .name("S1 · A control's padding on a handheld"),
        decided(
            "2026-11-27, #2926",
            "A mark beside text is the size of a large icon: 16px at a desk and 22px on a handheld. A tool call's icon, the working line's mark and the words after them then line up. A task's ring is the same size.",
        )
        .name("S2 · A mark beside text on a handheld"),
        decided(
            "2026-11-27, #2926",
            "An icon among text is the size of that text, as at a desk: 15px among detail or code text and 17px among body text. A button's icons use the same sizes.",
        )
        .name("S3 · An icon among text on a handheld"),
        decided(
            "2026-11-27, #2926",
            "A small bar is 40px tall on a handheld, so it holds a small button with room above and below, as at a desk. A banner, the only thing sized from it there, was already that tall.",
        )
        .name("S5 · A small bar on a handheld"),
        decided(
            "2026-11-26, #2918",
            "This spacing is set by the text, like line spacing: paragraphs are 0.75 of a rem apart, and list items a quarter of their text size. A reply keeps its proportions at any text size, as the kit's own spacing does on a handheld.",
        )
        .name("S6 · Spacing between a reply's paragraphs and a list's items"),
        decided(
            "2026-12-10, #3276",
            "On a handheld, a chip and a pill are as tall as a small control, 32px, a small chip is 24px, and a badge and a label are 22px. A desk's sizes don't change. A chip stays as tall as a small control at both.",
        )
        .name("F1 · How tall chips, pills, badges and labels are on a handheld"),
        decided(
            "2026-12-10, #3277",
            "A component's fixed size grows on a handheld with the text it holds or sits beside. A key is 19px, the cache mark 14px, a toggle 44 by 24px, and the copy button a small control, 32px. An empty pane's mark is 87px, and its words wrap at 486px, so on a phone they wrap at the screen. A desk's sizes don't change.",
        )
        .name("F2 · Whether a component's fixed size grows on a handheld"),
        decided(
            "2026-12-10, #3278",
            "A changed block in a rendered diff keeps its 4px corner and the 2px above and below it, and both have names: a corner for a changed block, and a length of the rendered diff. The bar beside a changed line of a diff is a quote's rule, 2px, as a changed block's is.",
        )
        .name("F5 · A changed block's corner and the room around it"),
        decided(
            "2026-12-10, #3279",
            "A handheld's top bar is 44 points tall with the line under it, as every bar is. Its row is 43 points, and the buttons in it are squares as tall as the row.",
        )
        .name("F7 · How tall a handheld's top bar is"),
        section("Principles").id("principles").of([
            says("The principles every space, corner and size follows."),
            stack().of([
                principle(
                    "Related things sit closer together",
                    "A project's row and its workspaces are closer to each other than to the next project. The space between things shows how they're grouped.",
                ),
                principle(
                    "Six steps of space",
                    "Every gap, padding and margin is one of six steps on a 4px grid, chosen by name. A new space is a choice among six.",
                ),
                principle(
                    "Not every length is a space",
                    "A length that lines something up, keeps clear of something the app doesn't lay out, or belongs to a drawing is set by its purpose, not by a step.",
                ),
                principle(
                    "Corners match what they're on",
                    "Controls have a control's corners and cards have a card's. A row inside a card has a smaller corner that fits inside the card's.",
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
        section("In use").id("use").of([
            says("The steps, corners and sizes where the app uses them, shown with gallery screens."),
            part("A whole window").id("window").of([
                says("In the sidebar, a project and its workspaces sit closer to each other than to the next project. Every bar, row and control is one of its few sizes."),
                screen("cache-expiring").id("chat").window(),
            ]),
            part("A card and its controls").id("card").of([
                says("A card's corners, with the smaller corners of the buttons inside it."),
                screen("card-kinds").id("cards").cut(372, 150, 536, 340),
            ]),
            part("On an iPhone").id("iphone").of([
                says("The same bars, rows and controls, larger for touch, with the same spaces and corners. A project's workspaces sit closer to each other than to the next project here too."),
                screen("phone/workspaces").id("phone-workspaces"),
            ]),
        ]),
    ])
}
