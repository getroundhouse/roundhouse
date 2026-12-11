// The Space and shape foundation board: the open questions, the principles, and every step of space, corner and size
// as the app draws it. Sizes are drawn from `look` as the board is drawn, at a desk's sizes and a handheld's, and
// they're shown in use with gallery screens. An option that changes a size is built in the `on_boards` of `look` or
// `transcript`. Three things are written by hand, and no test checks them: the open questions' words, whose sizes are
// copied from their issues, the Decided entries, and the box one screen is cut to.

use board::prelude::*;

// One principle: its name and the reason for it.
fn principle(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

// What an option is, in words. Each option is drawn in the question's issue, at a handheld's sizes.
fn described(what: &str) -> Part {
    text(what).width(320).typeset(Type::Body).ink(Color::text_muted())
}

// F1's components as the app draws them, the same at a desk and on a handheld.
fn f1_as_desk(_: Reach) -> Part {
    stack().gap(Space::Medium).align(Align::Start).of([
        frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "notice")),
        frame("pill", look::pill(PillKind::Plain, "rg notice")),
        frame("small-chip", look::chip(ChipKind::File, ChipSize::Small, "hub")),
        frame("badge", look::badge(BadgeKind::Plain, "Ready")),
    ])
}

fn f1_small_control(_: Reach) -> Part {
    reuse(
        "small-control",
        stack().gap(Space::Medium).align(Align::Start).of([
            frame("chip", look::on_boards::chip_as_small_control(ChipKind::File, ChipSize::Regular, "notice")),
            frame("pill", look::on_boards::pill_as_small_control(PillKind::Plain, "rg notice")),
            frame("small-chip", look::on_boards::chip_as_small_control(ChipKind::File, ChipSize::Small, "hub")),
            frame("badge", look::on_boards::taller_badge(BadgeKind::Plain, "Ready")),
        ]),
    )
}

fn f1_with_text(_: Reach) -> Part {
    reuse(
        "with-text",
        stack().gap(Space::Medium).align(Align::Start).of([
            frame("chip", look::on_boards::chip_with_text(ChipKind::File, ChipSize::Regular, "notice")),
            frame("pill", look::on_boards::pill_with_text(PillKind::Plain, "rg notice")),
            frame("small-chip", look::on_boards::chip_with_text(ChipKind::File, ChipSize::Small, "hub")),
            frame("badge", look::on_boards::taller_badge(BadgeKind::Plain, "Ready")),
        ]),
    )
}

// F2's key, on a handheld with a pointer, since a key shows only with one.
fn f2_grow(_: Reach) -> Part {
    frame("grown-key", look::on_boards::grown_key(KeyKind::Capped, "cmd-k"))
}

fn f2_as_desk(_: Reach) -> Part {
    frame("key", look::key(KeyKind::Capped, "cmd-k"))
}

// F7's top bar, as an iPhone draws a chat's, across a phone's width, 402 points, as the iPhone's gallery has it.
fn f7_45(_: Reach) -> Part {
    stack().width(402).of([frame(
        "bar-45",
        look::top_bar("Show PR state in the sidebar")
            .under("sidebar-pr-state")
            .start(look::icon_button("back", ButtonKind::Borderless, ControlSize::Large, Lucide::ChevronLeft))
            .end(look::icon_button("more", ButtonKind::Borderless, ControlSize::Large, Lucide::Ellipsis)),
    )])
}

fn f7_44(_: Reach) -> Part {
    stack().width(402).of([frame(
        "bar-44",
        look::on_boards::top_bar_with_its_line(
            look::top_bar("Show PR state in the sidebar")
                .under("sidebar-pr-state")
                .start(look::icon_button("back", ButtonKind::Borderless, ControlSize::Large, Lucide::ChevronLeft))
                .end(look::icon_button("more", ButtonKind::Borderless, ControlSize::Large, Lucide::Ellipsis)),
        ),
    )])
}

// F5's blocks as a rendered diff draws them today: a list's item that was removed, then as it was added.
fn f5_blocks() -> Part {
    stack().width(560).fill(Color::pane()).ink(Color::text()).of([
        frame(
            "removed",
            transcript::removed_block(
                "removed",
                "- **The sidebar shows every workspace's pull request.** Only a workspace that's open knows its pull request.",
            ),
        ),
        frame(
            "added",
            transcript::added_block(
                "added",
                "- **The sidebar shows every workspace's pull request,** as the hub last saw it, whether or not the workspace is open.",
            ),
        ),
    ])
}

// F5's blocks as B would draw them.
fn f5_blocks_as_a_control() -> Part {
    stack().width(560).fill(Color::pane()).ink(Color::text()).of([
        frame(
            "removed",
            transcript::on_boards::block_as_a_control(transcript::removed_block(
                "removed",
                "- **The sidebar shows every workspace's pull request.** Only a workspace that's open knows its pull request.",
            )),
        ),
        frame(
            "added",
            transcript::on_boards::block_as_a_control(transcript::added_block(
                "added",
                "- **The sidebar shows every workspace's pull request,** as the hub last saw it, whether or not the workspace is open.",
            )),
        ),
    ])
}

// F5's edit, as its line's preview shows it today.
fn f5_preview(id: &str) -> Part {
    frame(
        id,
        transcript::edit_preview("crates/signals/src/signal.rs").edit(
            "            Self::Stop => Self::Stop,\n        }\n    }\n\n    /// What the signal shows",
            "            Self::Stop => Self::Stop,\n        }\n    }\n\n    /// Whether a train may pass the signal without stopping.\n    pub fn may_pass(self) -> bool {\n        !matches!(self, Self::Stop)\n    }\n\n    /// What the signal shows",
        ),
    )
}

// F5's edit, with a quote's rule as its changed lines' bar, as A and B would draw it.
fn f5_preview_with_a_rule(id: &str) -> Part {
    frame(
        id,
        transcript::on_boards::preview_with_a_quotes_rule(transcript::edit_preview("crates/signals/src/signal.rs").edit(
            "            Self::Stop => Self::Stop,\n        }\n    }\n\n    /// What the signal shows",
            "            Self::Stop => Self::Stop,\n        }\n    }\n\n    /// Whether a train may pass the signal without stopping.\n    pub fn may_pass(self) -> bool {\n        !matches!(self, Self::Stop)\n    }\n\n    /// What the signal shows",
        )),
    )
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
        says("How Roundhouse spaces and sizes things: the principles, and every step of space, corner and size as this checkout draws it. Four questions are open."),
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
        question("F1", "How tall are chips, pills, badges and labels on a handheld?").of([
            says("A chip and a pill are 24px tall, a small chip 20px, and a badge and a label 18px, at a desk and on a handheld. Their text is larger on a handheld, so it has no room. No option changes a desk's sizes, so each is drawn on a handheld: a chip, a pill, a small chip and a badge. A is the app as it is, and B and C are built as they would be, for boards only. The sizes are from #3276."),
            option("f1-as-desk", "As at a desk: 24, 24, 20 and 18px").of([
                each([Reach::Handheld]).draws(f1_as_desk),
                cost("Nothing changes. A chip's 17px text has no room above or below it, and a badge's 15px text is taller than the badge."),
            ]),
            option("f1-small-control", "As a small control: 32, 32, 24 and 22px").of([
                each([Reach::Handheld]).draws(f1_small_control),
                cost("Every iPhone picture with one of them changes. They haven't been counted."),
            ]),
            option("f1-with-text", "Taller with their text: 29, 28, 24 and 22px").of([
                each([Reach::Handheld]).draws(f1_with_text),
                cost("A chip and a pill are both 24px today, and would differ. Nothing else uses any of these sizes, so each is a new value."),
            ]),
            recommend("f1-small-control", "The spec says a chip is as tall as a small control. This keeps that true on a handheld."),
        ]),
        question("F2", "Does a component's fixed size grow on a handheld?").of([
            says("Some components have a size that isn't a foundation: a key is 16px, the cache mark 11px, a toggle 36 by 20px and the copy button 24px. Each is the same at a desk and on a handheld today. Each option is drawn with a key on a handheld with a pointer, such as an iPad with a keyboard, since a key shows only with a pointer. A is built as it would be, for boards only, and B is the app as it is. Only the key is drawn so far. The sizes are from #3277, and F1 asks the same about chips, so the two are best answered together."),
            option("f2-grow", "Grow with their text").of([
                each([Reach::Handheld]).draws(f2_grow),
                cost("A key is 19px, the cache mark 14px, a toggle 44 by 24px, and the copy button 32px, which is a small control. Each size needs a second value for a handheld, and every iPhone picture with a key, a toggle, the cache mark or a copy button changes."),
            ]),
            option("f2-as-desk", "As at a desk").of([
                each([Reach::Handheld]).draws(f2_as_desk),
                cost("Nothing changes, and each size has one value. A key's 12px text nearly fills it. The copy button is smaller than every other button on a handheld, and smaller than the 44-point area a tap needs."),
            ]),
            recommend("f2-grow", "Each component keeps its proportion to its text, as a chip would in F1."),
        ]),
        question("F5", "What corner and padding does a changed block have?").options(Arrange::Across).of([
            says("A block that changed is tinted where a Markdown file's diff is shown rendered, with a quote's 2px rule at its left. Its right corners are rounded 4px, and it has 2px above and below. Neither has a name, and 2px isn't a step of space. An edit's preview marks its changed lines with a 3px bar. Each option shows a removed and an added block, then an edit's preview, drawn by the app's code: C as it is, and A and B as they would be built, for boards only."),
            option("f5-name", "Name what's there").of([
                reuse("f5-name-blocks", f5_blocks()),
                f5_preview_with_a_rule("f5-name-preview"),
                described("A new corner for a changed block, 4px. The 2px above and below get a name too, as a length of the rendered diff. The preview's bar becomes a quote's rule, 2px."),
                cost("The preview's bar is 1px narrower, so the desktop pictures with an edit's preview change."),
            ]),
            option("f5-control", "A control's corner and a step of space").of([
                reuse("f5-control-blocks", f5_blocks_as_a_control()),
                f5_preview_with_a_rule("f5-control-preview"),
                described("A control's corner, 6px, with XSmall, 4px, above and below. The preview's bar is 2px."),
                cost("Nothing new is named. The block reads as a control, and blocks sit further apart. The gallery's picture of a rendered diff changes, and so do those with an edit's preview."),
            ]),
            option("f5-later", "Leave it until the proposal's screen is designed").of([
                reuse("f5-later-blocks", f5_blocks()),
                f5_preview("f5-later-preview"),
                described("The block and the bar stay as they are today."),
                cost("Nothing changes now. The corner stays without a name, and the two bars stay different widths."),
            ]),
            recommend("f5-name", "The block doesn't move, and every corner the app rounds then has a name."),
        ]),
        question("F7", "Is a handheld's top bar 44 or 45 points tall?").options(Arrange::Across).of([
            says("A regular bar is 44 points on a handheld, counting the line under it. The top bar is 44 points without its line and 45 with it, so that the large squares it holds, 44 points tall, fit. Each option is a chat's top bar on an iPhone, at its true size. A is the app as it is, and B is built as it would be, for boards only. The sizes are from #3279."),
            option("f7-45", "45 points with its line, as built").of([
                each([Reach::Handheld]).draws(f7_45),
                described("A 44-point row, as tall as a large square, with its line under it."),
                cost("Nothing changes. The top bar is then the one bar measured without its line."),
            ]),
            option("f7-44", "44 points with its line, like every bar").of([
                each([Reach::Handheld]).draws(f7_44),
                described("A 43-point row and its line, holding squares of 43 points."),
                cost("Every bar is measured the same way. The squares are a point smaller than a large control, and every iPhone picture with a top bar changes by a point."),
            ]),
            recommend("f7-45", "Nothing changes, and the squares stay as tall as a large control."),
        ]),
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
                    "On a handheld, controls, bars, rows and icons are larger so they can be touched. Spaces and corners stay the same. The one exception is spacing set by the text, such as between a reply's paragraphs, which grows with the text.",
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
