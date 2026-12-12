// The Dimensions foundation board: how each client is designed for its device, the three dimensions what's drawn
// varies by, what each decides, and what each app starts with. Each dimension and where each width starts are drawn
// from `look` as the board is drawn. The gallery's screens show what isn't built.

use board::prelude::*;

// The same button and line of text, at the sizes of the reach they're drawn at.
fn sized(_: Reach) -> Part {
    stack().gap(Space::Small).align(Align::Start).of([
        text("What do you want to work on?").typeset(Type::Body).ink(Color::text()),
        frame("add", look::button("add", ButtonKind::Outlined, ControlSize::Regular, "Add").icon(Lucide::Plus)),
    ])
}

// The new workspace dialog's Create button, with the key that presses it after its words, which shows only with a
// pointer.
fn create() -> Part {
    frame(
        "create",
        look::button("create", ButtonKind::Main, ControlSize::Regular, "Create").after(look::key(KeyKind::Plain, "enter")),
    )
}

fn pressed_by(_: Input) -> Part {
    create()
}

fn drawn_on(_: Combination) -> Part {
    create()
}

fn widths(_: Reach) -> Part {
    frame("widths", values::widths())
}

// A row that opens another screen, which has a chevron only in a compact layout.
fn settings_row(_: Width) -> Part {
    stack().width(240).of([frame("row", look::list_row("row", RowSize::Regular).opens().child("Settings"))])
}

pub fn dimensions() -> Board {
    board("Dimensions").status(Status::ReadyForReview).of([
        says("How Roundhouse is designed for each device: the three dimensions what's drawn varies by, what each decides, and what each app starts with."),
        section("Principles").id("principles").of([
            says("The principles every client is designed by."),
            stack().of([
                explained(
                    "Each client is designed for its device",
                    "A phone isn't the desktop made smaller, and a tablet isn't a phone made bigger. The same records, behaviour, chat and look make them one product.",
                ),
                explained(
                    "Not one scale factor",
                    "A phone is held closer, touched rather than pointed at, and has room for one thing at a time. The desktop scaled up for it would have hover where nothing hovers, and three panes where one fits.",
                ),
                explained(
                    "One design system for every client",
                    "A system for each client would keep the brand twice and let it drift, and build a button twice. The colours, the status mark, the icons, the app icon and motion are shared exactly.",
                ),
                explained(
                    "Drawn for a combination, not a device",
                    "A combination is one value of each dimension. One device can be several shapes: a foldable opens, a tablet has a trackpad attached, and a desktop window is made narrow.",
                ),
                explained(
                    "Each dimension decides one thing",
                    "Reach decides the sizes, input how a component responds, and width the layout. Each value comes in with the first client that uses it.",
                ),
                explained(
                    "A component is shared unless a dimension decides it",
                    "So a tablet with a trackpad, or a desktop window made narrow, gets what fits it rather than what its device usually has.",
                ),
                explained(
                    "Screens are never shared",
                    "Each client lays out its own screens for what it's used for there. The transcript is the one view every client shares, since a chat is the same everywhere.",
                ),
                explained("A state isn't a dimension", "Pressed or failed is a state of a component or a screen, drawn in every combination."),
            ]),
        ]),
        section("Reach").id("reach").of([
            says("A desk or a handheld, which decides the foundations' values and is the device's, so it doesn't change while the app runs."),
            stack().of([
                explained(
                    "A value for each reach, chosen for the device",
                    "Every kind of text and size of control, bar, row and icon has a desk's value and a handheld's. A handheld's start from the platform's own guidance, such as 17-point body text and 44-point bars and rows, and are settled by eye on a device. Space, colour and corners are the same at both.",
                )
                .of([each(Reach::ALL).draws(sized)]),
                explained(
                    "A size takes its reach from where it's drawn",
                    "So part of a window can be drawn at another reach than the window's, as this board draws a handheld's sizes beside a desk's.",
                ),
                explained(
                    "A handheld's bar across the top goes by reach",
                    "Every screen on a phone or a tablet has one, at any width, and a desk never does.",
                ),
            ]),
        ]),
        section("Input").id("input").of([
            says("A pointer or touch, which decides how a component responds and can change while the app runs, as a trackpad is attached to a tablet."),
            stack().of([
                explained(
                    "A component responds as its input asks",
                    "A component means the same on every client. Only a pointer shows the key that presses a button, and a tooltip, since nothing rests on a touch screen.",
                )
                .of([each([Input::Pointer, Input::Touch]).draws(pressed_by)]),
                explained(
                    "A tap and a long press stand in for the pointer",
                    "Under touch, what shows while the pointer rests on something opens on a tap, and what a right-click offers opens on a long press, as an iPhone's own apps do.",
                ),
                explained(
                    "The pointer says what a thing is",
                    "It's a hand over anything that can be pressed, even when a press wouldn't change anything just then, and an arrow over what's greyed out or waiting, and over what only shows something while the pointer rests on it. It's an open hand over what can be dragged, closed while it's dragged, and an I-beam over text that can be typed in or selected.",
                ),
                explained(
                    "Not built: a tap over 44 points, and a press",
                    "Under touch, a button should take a tap over at least 44 points whatever size it's drawn, as iOS asks, and show that it's pressed rather than that something is over it. Until it does, what's tapped most on a handheld is drawn at 44 points.",
                ),
            ]),
        ]),
        section("Width").id("width").of([
            says("Compact, regular or wide, which decides the layout and changes while the app runs, as a foldable opens, a tablet shares its screen or a window is resized."),
            stack().of([
                explained(
                    "A layout is designed for a width, not a device",
                    "Compact serves a phone and a closed foldable, regular a tablet and an open foldable, and wide the desktop's sidebar, chat and changes. A client lays itself out again as its width changes.",
                ),
                explained(
                    "A width starts at a number of rems",
                    "Rems rather than points, so a layout has room for as many words at every reach. A handheld's text is bigger, so it gets a narrower layout than a desk at the same size.",
                )
                .of([each(Reach::ALL).draws(widths)]),
                explained(
                    "What needs room goes by width",
                    "A regular or wide layout opens a dialog where a compact one opens a sheet, or the whole screen for a task of several steps. Tabs become a menu under the screen's title.",
                )
                .of([across()
                    .gap(Space::XXLarge)
                    .align(Align::Start)
                    .of([screen("phone/new-workspace").id("compact"), screen("new-workspace").id("wide")])]),
                explained(
                    "Only a compact layout's rows have a chevron",
                    "A row that opens another screen has one, since in a wider layout what it opens shows beside the list.",
                )
                .of([each(Width::ALL).draws(settings_row)]),
                explained(
                    "A sidebar lists, and the pane is for reading",
                    "A sidebar is too narrow for anything read at length, such as a plan, a table or options compared side by side, and widening it takes room from the chat. So such things open in a tab in the pane, never in a sidebar.",
                ),
                explained(
                    "A change of width keeps what's open",
                    "The same workspace, chat and panel stay open in the new layout, scrolled where they were, as when a foldable opens.",
                ),
                explained(
                    "Not built: a layout for every width",
                    "The desktop app lays out its wide layout and the iPhone app its compact one, whatever their width. So a desktop window made narrow keeps three panes, and an iPad, which is regular, lays out a phone's screens with no chevrons.",
                )
                .of([screen("phone/ipad-workspaces").id("ipad")]),
            ]),
        ]),
        section("What each app starts with").id("combinations").of([
            says("Each app starts with a reach and an input, and takes its width from its window."),
            stack().of([
                explained(
                    "The desktop app and the iPhone app",
                    "The desktop app starts as a computer, at a desk with a pointer, on a Mac, Windows or Linux. The iPhone app starts as a phone, at a handheld with touch.",
                )
                .of([each([Combination::COMPUTER, Combination::PHONE]).draws(drawn_on)]),
                explained(
                    "An app may leave a feature out",
                    "An app leaves out a feature that doesn't make sense there, or isn't built there yet, and a board doesn't draw it for that app.",
                ),
            ]),
        ]),
        section("Not a dimension yet").id("not-yet").of([
            says("What would be a dimension if the app had it."),
            stack().of([
                explained("A theme", "A light theme would give every colour a second value, as reach gives every size one. The app is dark only."),
                explained(
                    "A person's own text size",
                    "The app sets its text at its own sizes, whatever size a person has asked their device for. #3643 asks whether it should follow theirs.",
                ),
            ]),
        ]),
    ])
}
