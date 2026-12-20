// Computer use: agents working in the apps on the computer a workspace runs on, as
// `docs/guide/concepts/computer-use.md` says. This board holds what a chat shows of it: where it sits, its steps, the
// question that allows an app and what follows it, a step that failed and a chat waiting for an app. Settings' parts
// join it once a board can draw them. What isn't built yet is in `client_transcript::on_boards`.
use board::prelude::*;

// A turn's steps in an app, at the chat's width. The last has Show, except in a compact layout, where the room goes to
// the words.
fn steps(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => stack().width(866).pad_x(Space::Small).gap(Space::Small).of([
            frame("opened", client_transcript::call_line("opened", Lucide::AppWindow, "Opened Tides")),
            frame("typed", client_transcript::call_line("typed", Lucide::AppWindow, "Typed 94110 into Location in Tides")),
            frame(
                "forecast",
                client_transcript::call_line("forecast", Lucide::AppWindow, "Clicked Forecast in Tides").action(look::button("show-forecast", ButtonKind::Outlined, ControlSize::Small, "Show")),
            ),
        ]),
        Width::Compact => stack().width(376).pad_x(Space::Small).gap(Space::Small).of([
            frame("opened", client_transcript::call_line("opened", Lucide::AppWindow, "Opened Tides")),
            frame("typed", client_transcript::call_line("typed", Lucide::AppWindow, "Typed 94110 into Location in Tides")),
            frame("forecast", client_transcript::call_line("forecast", Lucide::AppWindow, "Clicked Forecast in Tides")),
        ]),
    }
}

// A step still being taken: it says what it's doing, and the working line is under it. It has Show, as the last step
// in its app, except in a compact layout.
fn being_taken(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => stack().width(866).pad_x(Space::Small).gap(Space::Small).of([
            frame("before", client_transcript::call_line("before", Lucide::AppWindow, "Opened Tides")),
            frame(
                "clicking",
                client_transcript::call_line("clicking", Lucide::AppWindow, "Click Forecast in Tides").action(look::button("show-clicking", ButtonKind::Outlined, ControlSize::Small, "Show")),
            ),
            frame("working", client_transcript::on_boards::working("4.2s", None)),
        ]),
        Width::Compact => stack().width(376).pad_x(Space::Small).gap(Space::Small).of([
            frame("before", client_transcript::call_line("before", Lucide::AppWindow, "Opened Tides")),
            frame("clicking", client_transcript::call_line("clicking", Lucide::AppWindow, "Click Forecast in Tides")),
            frame("working", client_transcript::on_boards::working("4.2s", None)),
        ]),
    }
}

// The question, at the width of the composer it's asked in.
fn asked(_: Reach, width: Width) -> Part {
    match width {
        Width::Regular | Width::Wide => stack().width(896).of([frame("allow-tides", client_transcript::on_boards::allow_app("Tides"))]),
        Width::Compact => stack().width(377).of([frame("allow-tides", client_transcript::on_boards::allow_app("Tides"))]),
    }
}

// A step refused, with what the person said instead.
fn refused(_: Reach) -> Part {
    stack()
        .width(560)
        .pad_x(Space::Small)
        .of([frame("refused", client_transcript::on_boards::refused_step("Open Tides", "Use the simulator instead"))])
}

// A step that couldn't be taken, since Roundhouse is missing permissions it needs.
fn failed(_: Reach) -> Part {
    stack()
        .width(560)
        .pad_x(Space::Small)
        .of([frame("failed", client_transcript::on_boards::failed_step("Couldn't open Tides", "Error", "Roundhouse is missing permissions"))])
}

// A chat waiting for an app another chat is using, before its first step in it.
fn waiting(_: Reach) -> Part {
    stack().width(560).pad_x(Space::Small).gap(Space::Small).of([
        frame("opening", client_transcript::call_line("opening", Lucide::AppWindow, "Open Tides")),
        frame("waiting", client_transcript::on_boards::working("1m, 4.2s", Some("Waiting for Tides, which another chat is using"))),
    ])
}

pub fn computer_use() -> Board {
    board("Computer use").status(Status::Ready).of([
        says("What a chat shows while an agent works in the apps on the computer its workspace runs on: its steps, the question that lets it use an app and what follows it, a step that failed, and a chat waiting for an app. Settings' parts join the board once a board can draw them."),
        section("Where it sits").id("where").of([
            says("These scenes show the two places in a chat where computer use adds controls."),
            stack().of([
                explained(
                    "A turn's steps",
                    "Each step in an app is a line in the turn, as each step in the browser is. It opens to what it was given and what came back, with a picture where the agent took a screenshot.",
                )
                .of([scene("tool-browser-opened").window().cut(561, 80, 944, 780)]),
                explained(
                    "The question in the composer's place",
                    "The first time an agent wants an app in a chat, the chat asks, in the panel that asks to use a tool.",
                )
                .of([scene("approval-mcp").window().cut(561, 80, 944, 780)]),
            ]),
        ]),
        section("A turn's steps").id("steps").of([
            says("Each step names its app in its words, and the last step in each app has Show, which brings the app's window to your screen. A compact layout, such as the iPhone app's, has no Show, to give the words more room, and nor does a workspace on another computer, whose window is on another screen."),
            across()
                .gap(Space::XXLarge)
                .align(Align::Start)
                .of([each([Reach::Desk]).down([Width::Wide]).draws(steps), each([Reach::Handheld]).down([Width::Compact]).draws(steps)]),
        ]),
        section("A step being taken").id("being-taken").of([
            says("Until it's taken, a step says what it's doing, and the working line is under it, as for any call. It has Show, as the last step in its app, except in a compact layout or for a workspace on another computer."),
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
            says("A step that couldn't be taken has the red line any failed call has, saying why. Here, Roundhouse is missing permissions on the computer the workspace runs on, which the agent can help with."),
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
