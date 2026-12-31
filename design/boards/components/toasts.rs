// Desktop toasts leave the work in place. The affected item holds any lasting consequence.
use board::prelude::*;
use look::ToastKind;
use look::on_boards::ButtonState;

fn sample(example: look::Toast) -> Part {
    stack().width(392).height(140).pad(Space::Large).fill(Color::pane()).of([frame("toast", example)])
}

fn close(state: Variant<ButtonState>) -> Part {
    stack()
        .width(392)
        .pad(Space::Large)
        .fill(Color::pane())
        .of([frame("dismiss", look::on_boards::toast_sample(look::on_boards::archive_toast(), state.value()))])
}

fn kinds() -> Part {
    section("What happened?").id("kinds").of([
        says("Use the soft left edge to distinguish outcomes. Write the message so it makes sense without color. Give a reason only when it helps."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Error").width(392).of([
                reuse("error", sample(look::toast("save", ToastKind::Error, "Couldn’t save notes.md").detail("because the disk is full."))),
                says("Work failed and needs recovery. Keep the unsaved edit in the file tab."),
            ]),
            part("Warning").width(392).of([
                reuse(
                    "warning",
                    sample(look::toast("mic", ToastKind::Warning, "Your headset disconnected.").detail("Using the built-in mic.")),
                ),
                says("Something needs attention. Dictation can continue on a different microphone."),
            ]),
            part("Success").width(392).of([
                reuse("success", sample(look::toast("ready", ToastKind::Success, "Dictation is ready."))),
                says("Confirm a result worth knowing after a wait. Skip it if the result is already obvious."),
            ]),
            part("Information").width(392).of([
                reuse(
                    "information",
                    sample(look::toast("tools", ToastKind::Information, "New tools will be available").detail("on your next turn.")),
                ),
                says("A change in timing or context needs no action. Give it a warm gray edge."),
            ]),
        ]),
    ])
}

fn content() -> Part {
    section("How the message fits").id("content").of([
        says("Leave 16 pt before the message and 14 pt above and below the row. Let the outcome and explanation wrap together. Center the close button beside the message. With an action below, keep it beside the first line."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("Outdated search result").width(392).of([
                reuse("search", sample(look::on_boards::search_toast())),
                says("The search palette has closed. A new search will refresh the results."),
            ]),
            part("Failed archive").width(392).of([
                reuse("archive", sample(look::on_boards::archive_toast())),
                says("The workspace still exists. Its row keeps the warning after this closes."),
            ]),
            part("Longer names").width(392).of([
                reuse(
                    "wrap",
                    sample(look::toast("long-name", ToastKind::Warning, "Couldn’t archive release-prep.").detail("Another app is using its folder.")),
                ),
                says("Keep enough of the name to tell items apart. Give it the full width up to the close button."),
            ]),
            part("Return to setup").width(392).of([
                reuse(
                    "setup",
                    sample(
                        look::toast("setup", ToastKind::Warning, "Gmail wasn’t added.")
                            .detail("Sign-in timed out in roundhouse.")
                            .action(look::button("review", ButtonKind::Outlined, ControlSize::Small, "Review setup")),
                    ),
                ),
                says("Review setup opens the draft in the original project. It never starts another sign-in."),
            ]),
        ]),
    ])
}

fn lifetime() -> Part {
    section("When it goes away").id("lifetime").of([
        says("Let people keep typing when a toast appears. Announce the outcome without moving focus. Give each close button an accessible name that identifies the event."),
        each(variants([ButtonState::Rest, ButtonState::Hover, ButtonState::Pressed, ButtonState::Focus])).draws(close),
        stack().of([
            explained(
                "Time out by default",
                "Give each toast six seconds from when it appears. Pause while the pointer or keyboard focus is inside it. Resume when both leave. Closing one toast leaves the others alone.",
            )
            .id("close"),
            explained(
                "Keep a toast only by exception",
                "A persistent toast has the same close button and no timer. Reserve it for a consequence someone can still prevent and might otherwise miss. A continuing condition such as a disconnected hub belongs with the hub.",
            ),
            explained(
                "Retire stale actions",
                "When the task recovers, remove the obsolete notice. If opening the original work would discard a draft, leave the shortcut out.",
            ),
        ]),
    ])
}

fn beside() -> Part {
    stack().width(592).of([
        scene("notice-wide").id("wide-chat").cut(1072, 640, 592, 220),
        stack()
            .at(216, 0)
            .width(360)
            .height(204)
            .justify(Justify::End)
            .gap(Space::Small)
            .of([frame("second", look::on_boards::search_toast()), frame("first", look::on_boards::archive_toast())]),
    ])
}

fn above() -> Part {
    stack().width(592).of([
        scene("notice-narrow").id("narrow-chat").cut(336, 640, 592, 220),
        stack().at(216, 0).width(360).height(148).justify(Justify::End).of([frame("lifted", look::on_boards::archive_toast())]),
    ])
}

fn placement() -> Part {
    section("One stack per window").id("position").of([
        says("Anchor the stack to the bottom right. Keep that corner when either sidebar closes. Show up to two toasts, with the newer one above the older one."),
        says("When both places are taken, wait in arrival order. Fill either opening with the next toast. Combine repeats for the same action and item. Drop a waiting toast if the problem clears."),
        across().align(Align::Start).gap(Space::XXLarge).of([
            part("1,664 pt · Room beside the draft").width(592).of([
                beside(),
                says("Give each toast 360 pt so a filename and the action can fit on one line. Leave a small gap between them and a larger margin at the window edge."),
            ]),
            part("928 pt · Keep the controls clear").width(592).of([
                above(),
                says("Raise the whole stack just enough to clear the composer controls. It can briefly cover draft text. Keep Send, Stop and dictation reachable."),
            ]),
        ]),
    ])
}

pub fn toasts() -> Board {
    board("Toasts").status(Status::Ready).of([
        says("Show a toast when an outcome matters now and the person could miss it. Leave a way to resolve unfinished work where it happened."),
        kinds(),
        content(),
        placement(),
        lifetime(),
    ])
}
