// Computer use: agents working in the apps on your computer, as `docs/guide/concepts/computer-use.md` says. This board
// holds what a chat shows of it: where it sits, its steps, the question that allows an app and what follows it, a step
// that failed and a chat waiting for an app. Settings' parts join it once a board can draw them. What isn't built yet
// is in `transcript::on_boards`.

use board::prelude::*;

// One place in the app the feature adds to: its name, what it adds there, and the gallery's window of it as it is.
fn place(name: &str, adds: &str, window: Part) -> Part {
    stack().gap(Space::Medium).of([
        text(name).typeset(Type::PageTitle).ink(Color::text()),
        text(adds).width(860).typeset(Type::Body).ink(Color::text_muted()),
        window,
    ])
}

// A turn's steps in an app, at the chat's width. The last has Show, except in a compact layout, where the room goes to
// the words.
fn steps(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => stack().width(866).pad_x(Space::Small).gap(Space::Small).of([
            frame("opened", transcript::call_line("opened", Lucide::AppWindow, "Opened Tides")),
            frame("typed", transcript::call_line("typed", Lucide::AppWindow, "Typed 94110 into Location in Tides")),
            frame(
                "forecast",
                transcript::call_line("forecast", Lucide::AppWindow, "Clicked Forecast in Tides").action(look::button("show-forecast", ButtonKind::Outlined, ControlSize::Small, "Show")),
            ),
        ]),
        Width::Compact => stack().width(376).pad_x(Space::Small).gap(Space::Small).of([
            frame("opened", transcript::call_line("opened", Lucide::AppWindow, "Opened Tides")),
            frame("typed", transcript::call_line("typed", Lucide::AppWindow, "Typed 94110 into Location in Tides")),
            frame("forecast", transcript::call_line("forecast", Lucide::AppWindow, "Clicked Forecast in Tides")),
        ]),
    }
}

// A step still being taken: it says what it's doing, and the working line is under it. It has Show, as the last step
// in its app, except in a compact layout.
fn being_taken(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => stack().width(866).pad_x(Space::Small).gap(Space::Small).of([
            frame("before", transcript::call_line("before", Lucide::AppWindow, "Opened Tides")),
            frame(
                "clicking",
                transcript::call_line("clicking", Lucide::AppWindow, "Click Forecast in Tides").action(look::button("show-clicking", ButtonKind::Outlined, ControlSize::Small, "Show")),
            ),
            frame("working", transcript::on_boards::working("4.2s", None)),
        ]),
        Width::Compact => stack().width(376).pad_x(Space::Small).gap(Space::Small).of([
            frame("before", transcript::call_line("before", Lucide::AppWindow, "Opened Tides")),
            frame("clicking", transcript::call_line("clicking", Lucide::AppWindow, "Click Forecast in Tides")),
            frame("working", transcript::on_boards::working("4.2s", None)),
        ]),
    }
}

// The question, at the width of the composer it's asked in.
fn asked(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => stack().width(896).of([frame("allow-tides", transcript::on_boards::allow_app("Tides"))]),
        Width::Compact => stack().width(377).of([frame("allow-tides", transcript::on_boards::allow_app("Tides"))]),
    }
}

// A step refused, with what the person said instead.
fn refused(_: Reach) -> Part {
    stack()
        .width(560)
        .pad_x(Space::Small)
        .of([frame("refused", transcript::on_boards::refused_step("Open Tides", "Use the simulator instead"))])
}

// A step that couldn't be taken, since Roundhouse doesn't have a permission it needs.
fn failed(_: Reach) -> Part {
    stack().width(560).pad_x(Space::Small).of([frame(
        "failed",
        transcript::on_boards::failed_step("Couldn't open Tides", "Error", "Roundhouse doesn't have Accessibility"),
    )])
}

// A chat waiting for an app another chat is using, before its first step in it.
fn waiting(_: Reach) -> Part {
    stack().width(560).pad_x(Space::Small).gap(Space::Small).of([
        frame("opening", transcript::call_line("opening", Lucide::AppWindow, "Open Tides")),
        frame("waiting", transcript::on_boards::working("1m, 4.2s", Some("Waiting for Tides, which another chat is using"))),
    ])
}

pub fn computer_use() -> Board {
    board("Computer use").of([
        says("What a chat shows while an agent works in the apps on your computer: its steps, the question that lets it use an app and what follows it, a step that failed, and a chat waiting for an app. Settings' parts join the board once a board can draw them."),
        decided(
            "2026-12-10",
            "In its words, such as Clicked Forecast in Tides, since it reads as a sentence, as the browser's steps do, and as the guide's example steps read.",
        )
        .name("C1 · How a step names its app"),
        decided(
            "2026-12-10",
            "On the last step in each app, since each Show brings the same window, as it is now rather than as the step left it.",
        )
        .name("C2 · Where Show is"),
        decided(
            "2026-12-10",
            "Deny, the word every question that asks to use a tool already uses, so the answers read the same everywhere. The guide's page says Deny too.",
        )
        .name("C3 · What the answer that refuses says"),
        decided("2026-12-11", "A compact layout has none, to give a step's words more room.").name("Show in a compact layout"),
        decided(
            "2026-12-10",
            "What it was given and what came back, as a browser step does, with a picture only where the agent took a screenshot. No step takes a picture it wasn't asked for.",
        )
        .name("What a step opens to"),
        decided(
            "2026-12-10",
            "Nothing. The panel goes and the steps go on, as after any tool's use you allow. The project's settings list the apps it always allows.",
        )
        .name("C4 · What the chat says once an app is allowed"),
        section("Where it sits").id("where").of([
            says("Computer use adds to two places a chat already has, each shown as the gallery draws it today."),
            stack().gap(Space::XXLarge).of([
                place(
                    "A turn's steps",
                    "Each step in an app is a line in the turn, as each step in the browser is. It opens to what it was given and what came back, with a picture where the agent took a screenshot.",
                    screen("tool-browser-opened").window().ring(596, 79, 866, 517),
                ),
                place(
                    "The question in the composer's place",
                    "The first time an agent wants an app in a chat, the chat asks, in the panel that asks to use a tool.",
                    screen("approval-mcp").window().ring(585, 408, 896, 436),
                ),
            ]),
        ]),
        section("A turn's steps").id("steps").of([
            says("Each step names its app in its words, and the last step in each app has Show, which brings the app's window to your screen. A compact layout, such as the iPhone app's, has no Show, to give the words more room."),
            across()
                .gap(Space::XXLarge)
                .align(Align::Start)
                .of([each([Reach::Desk]).down([Width::Wide]).draws(steps), each([Reach::Handheld]).down([Width::Compact]).draws(steps)]),
        ]),
        section("A step being taken").id("being-taken").of([
            says("Until it's taken, a step says what it's doing, and the working line is under it, as for any call. It has Show, as the last step in its app, except in a compact layout."),
            across().gap(Space::XXLarge).align(Align::Start).of([
                each([Reach::Desk]).down([Width::Wide]).draws(being_taken),
                each([Reach::Handheld]).down([Width::Compact]).draws(being_taken),
            ]),
        ]),
        section("The question that allows an app").id("allow").of([
            says("Asked in the composer's place, as a tool's use is: Allow in this chat, Always allow in this project, or Deny, with the row to type what to do instead. In a compact layout, the same panel at its width. Once you allow the app, the panel goes and the steps go on, with nothing said of the answer."),
            across()
                .gap(Space::XXLarge)
                .align(Align::Start)
                .of([each([Reach::Desk]).down([Width::Wide]).draws(asked), each([Reach::Handheld]).down([Width::Compact]).draws(asked)]),
        ]),
        section("A step refused").id("refused").of([
            says("Denied, the agent is told it can't use the app and carries on. The step it asked for has the quiet line a refused tool's use has, with what you said instead."),
            each(Reach::ALL).draws(refused),
        ]),
        section("A step that failed").id("failed").of([
            says("A step that couldn't be taken has the red line any failed call has, saying why. Here, Roundhouse doesn't have the Accessibility permission, which Settings' Permissions page turns on."),
            each(Reach::ALL).draws(failed),
        ]),
        section("An app another chat is using").id("waiting").of([
            says("Some apps can be used by only one chat at a time, such as one with a single project open at once. A second chat waits until the first is done with it, and says so on the working line, as it says a request is being tried again."),
            each(Reach::ALL).draws(waiting),
        ]),
        section("Not drawn yet").id("later").of([says(
            "Settings: the Computer use setting on General, the two rows on Permissions, and the apps a project always allows in its settings. A board can't draw them yet.",
        )]),
    ])
}
