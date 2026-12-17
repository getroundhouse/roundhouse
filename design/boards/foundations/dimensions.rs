// The Dimensions foundation board: the principles every client is designed by, then reach, input and width, each
// shown at its values with a line on what it decides. Each dimension's values and where each width starts are drawn
// from `look` as the board is drawn. Two gallery screens, cut by hand, show what needs room at each width.

use board::prelude::*;

// Body text, a button and a row, at the sizes of the reach they're drawn at.
fn sized(_: Reach) -> Part {
    stack().gap(Space::Medium).align(Align::Start).of([
        text("What do you want to work on?").typeset(Type::Body).ink(Color::text()),
        frame("add", look::button("add", ButtonKind::Outlined, ControlSize::Regular, "Add").icon(Lucide::Plus)),
        frame("row", look::list_row("row", RowSize::Regular).child("Settings")),
    ])
}

// The new workspace dialog's Create button, with the key that presses it after its words, which shows only with a
// pointer.
fn pressed_by(_: Combination) -> Part {
    frame(
        "create",
        look::button("create", ButtonKind::Main, ControlSize::Regular, "Create").after(look::key(KeyKind::Plain, "enter")),
    )
}

fn widths(_: Reach) -> Part {
    frame("widths", values::widths())
}

// The pointer's shape over something, drawn by an icon of that shape, since the system draws the pointer itself.
fn pointer(shape: Lucide, over: &str) -> Part {
    stack()
        .width(112)
        .gap(Space::Small)
        .align(Align::Center)
        .of([icon(shape).size(IconSize::Large).ink(Color::text()), text(over).canvas(Canvas::Label).ink(Color::text_muted())])
}

// New workspace, which needs room: a whole screen in a compact layout, and a dialog over the chat in a regular or wide
// one.
fn needs_room(width: Width) -> Part {
    match width {
        Width::Compact => screen("phone/new-workspace").id("compact").cut(0, 40, 402, 190),
        Width::Regular | Width::Wide => screen("new-workspace").id("wide").cut(297, 84, 724, 256),
    }
}

pub fn dimensions() -> Board {
    board("Dimensions").status(Status::ReadyForReview).of([
        says("How Roundhouse fits each device: the principles every client is designed by, then the three dimensions a design changes by."),
        section("Principles").id("principles").of([grid(2).gap(Space::XXLarge).of([
            explained(
                "Each client is designed for its device",
                "A phone isn't the desktop made smaller. The clients are one product because they share their records, behaviour, chat and look.",
            ),
            explained(
                "Not one scale factor",
                "A phone is held closer, touched, and has room for one thing at a time. The desktop scaled down would hover where nothing hovers, with three panes where one fits.",
            ),
            explained(
                "One design system for every client",
                "The colours, the status mark, the icons, the app icon and motion are shared exactly, so the brand doesn't drift and no button is built twice.",
            ),
            explained(
                "Designed for the dimensions, not a device",
                "What's drawn is designed for a reach, an input and a width, since one device can be several: a foldable opens, a tablet gets a trackpad, and a desktop window is made narrow.",
            ),
            explained(
                "Each dimension decides one thing",
                "Reach decides the sizes, input how a component responds, and width the layout. A value is added when the first client needs it.",
            ),
            explained(
                "A component is shared unless a dimension decides it",
                "So a tablet with a trackpad, or a narrow desktop window, gets what fits it, not what its device usually has.",
            ),
            explained(
                "Screens are never shared",
                "Each client lays out its screens for how it's used. The transcript is the one view they all share, since a chat is the same everywhere.",
            ),
            explained("A state isn't a dimension", "Pressed or failed is a state, and it's drawn at every reach, input and width."),
            explained(
                "An app may leave a feature out",
                "One that doesn't make sense there, or isn't built there yet. A board doesn't draw it for that app.",
            ),
        ])]),
        section("Reach").id("reach").of([
            says("Desk or handheld. It decides every size, and never changes while the app runs. The desktop app is at a desk, and the iPhone app at a handheld."),
            stack().of([explained(
                "Every size has a value for each reach",
                "Text, controls, bars, rows and icons. Space, colour and corners are the same at both.",
            )
            .of([each(Reach::ALL).draws(sized)])]),
        ]),
        section("Input").id("input").of([
            says("Pointer or touch. It decides how a component responds, and can change while the app runs. The desktop app starts with a pointer, and the iPhone app with touch."),
            stack().of([
                explained(
                    "A press always has a visible response",
                    "With a pointer, you can see the shortcut before you press. With touch, the key and its space disappear. Both show the same action in copper at the sizes for each reach.",
                )
                .of([each([Combination::COMPUTER, Combination::PHONE]).draws(pressed_by)]),
                explained("The pointer says what a thing is", "A hand even over a button that would do nothing just then.").of([across().gap(Space::Large).align(Align::Start).of([
                    pointer(Lucide::Pointer, "Can be pressed"),
                    pointer(Lucide::MousePointer2, "Greyed out, waiting, or shows on rest"),
                    pointer(Lucide::Hand, "Can be dragged"),
                    pointer(Lucide::HandGrab, "Being dragged"),
                    pointer(Lucide::TextCursor, "Text"),
                ])]),
                explained(
                    "A tap and a long press stand in for the pointer",
                    "A tap opens what a resting pointer would show, and a long press what a right-click offers.",
                ),
                explained(
                    "Not built: a tap over 44 points",
                    "A button should take a tap anywhere in 44 points, whatever size it's drawn, and show that it's pressed. Until it does, what's tapped most on a handheld is drawn 44 points high.",
                ),
            ]),
        ]),
        section("Width").id("width").of([
            says("Compact for a phone, regular for a tablet, and wide for the desktop's three panes. It decides the layout, and changes as a window is resized or a foldable opens."),
            stack().of([
                explained("A width starts at a number of rems", "So a handheld's bigger text gets a narrower layout on the same screen.").of([each(Reach::ALL).draws(widths)]),
                explained(
                    "What needs room goes by width",
                    "Compact opens a whole screen or a sheet where a wider layout opens a dialog, and its tabs become a menu.",
                )
                .of([each([Width::Compact, Width::Wide]).draws(needs_room)]),
                explained(
                    "Change the grouping before shrinking a target",
                    "Where there is room, line up search, related filters and the main action in one row. When words stop fitting, gather the filters in a menu or give them their own row. Keep the main action visible and the controls at their reach's sizes.",
                ),
                explained("A change of width keeps what's open", "The same workspace, chat and panel stay open, scrolled where they were."),
                explained(
                    "A sidebar lists, and the pane is for reading",
                    "A plan, a table or options side by side open in a tab in the pane, never in a sidebar.",
                ),
                explained(
                    "Keep the active pane usable",
                    "On desktop, rearrange content within its pane first. When the panes stop fitting together, put away secondary panes, then navigation. Restore the chosen widths as space returns. Stop at 480 points for the window.",
                ),
                explained("Not built: a wider layout on iPad", "The iPhone app still uses its compact layout on iPad."),
            ]),
        ]),
        section("Not a dimension yet").id("not-yet").of([stack().of([
            explained("A theme", "A light theme would give every colour a second value. The app is dark only."),
            explained(
                "A person's own text size",
                "The app doesn't follow the size a person asks their device for. #3643 asks whether it should.",
            ),
        ])]),
    ])
}
