// The Motion foundation board: the principles, every duration as `look` holds it, and what's decided but not built
// yet. No duration is written here outside the list of what isn't built, which is written by hand, and no test checks
// it. The marks use the same builders as the sidebar.

use board::prelude::*;

pub fn motion() -> Board {
    board("Motion").status(Status::Ready).of([
        says("How Roundhouse moves: the principles, every duration as this checkout draws it, and what's decided but not built yet."),
        section("Principles").id("principles").of([stack().of([
            explained(
                "Motion shows where something went",
                "A panel slides out past its edge, a row slides to its new place, and a scroll passes the rows on its way. What appears or goes in place fades. A right-click menu or a row's tooltip fades in at the pointer, which already shows where it came from.",
            ),
            explained(
                "Never slow enough to wait for",
                "Motion is quick, and what opens from something, such as a menu, is quicker still, since it's opened many times a day.",
            ),
            explained(
                "Slows as it arrives",
                "Use ease-out cubic for a quick response that settles gently. Lift starts more softly because the prompt and composer move in opposite directions. Each curve shows distance traveled over time.",
            )
            .of([frame("curve", values::curve())]),
            explained(
                "Lift from the first draft",
                "On Send, the composer moves down and widens as the first prompt lifts into the chat. Both settle within LIFT. When content would wrap differently, fade it into place. Creating an empty workspace moves only the composer. With Reduce Motion, use the final positions immediately and fade in the new content.",
            ),
            explained(
                "Continues from where it is",
                "A motion turned back partway doesn't jump. At rest it asks for no more frames, so an idle window draws nothing.",
            ),
            explained(
                "Work moves while it's happening",
                "The status mark's light, a task's ring and a subagent's robot move while the work goes on, and stop when it does. Here they're held still.",
            )
            .of([stack().id("marks").gap(Space::Large).of([
                each([Work::NoPr])
                    .down([Signal::Idle, Signal::Working, Signal::SettingUp, Signal::Background, Signal::Failed])
                    .draws(mark_sizes),
                frame("tasks", values::task_marks()),
            ])]),
            explained(
                "What follows a pointer goes by the pointer",
                "A list scrolling on under a drag, or anything else that follows a pointer or a finger, moves with it, not by a time.",
            ),
            explained(
                "What goes lets the pointer through",
                "A menu, a tooltip or a dialog on its way out no longer catches the pointer, since the eye has moved on.",
            ),
            explained(
                "What a click opens in the chat is open at once",
                "A call's block or a thought opens without growing, and the line clicked stays put, since a row that grew would lay the whole chat out on every frame.",
            ),
            explained(
                "The same at both reaches",
                "A handheld's own motion, such as a sheet coming up from the bottom, is designed with its screens.",
            ),
            explained("Each time is named for what it's for", "So two motions that take the same time today can change apart."),
            explained(
                "Reduce Motion is respected",
                "What slides or scrolls jumps to where it's going, and the mark, the ring and the robot hold still. Fades still fade, since a fade moves nothing across the screen.",
            ),
            explained(
                "A little more in the right places",
                "Motion can be more expressive where it helps, each place designed with the part it belongs to.",
            ),
        ])]),
        section("Immediate feedback").id("surfaces").of([
            says("For review with Surfaces."),
            stack().of([
                explained(
                    "A press is immediate",
                    "Change the fill as the press begins. Keep the outline, words and icon in place. If you drag out, cancel or release, show the resulting state at once. A quick second press never waits for the first to finish fading.",
                ),
                explained(
                    "Focus follows the keyboard",
                    "Move the focus line straight to the new target. A hover can still show under the pointer. Neither moves the control or leaves a fading copy of the line behind.",
                ),
                explained(
                    "Only the work keeps moving",
                    "If a press starts a wait, show progress in the space the action already has. Keep the surface still. The same immediate changes of fill and focus work with Reduce Motion.",
                ),
            ]),
        ]),
        section("Every duration").id("values").of([stack().of([explained(
            "Every duration, by name",
            "A bar is a pixel for each millisecond. REST is a wait, so its bar is hollow, and WORKING is how long background work takes to go round once.",
        )
        .of([frame("durations", values::durations())])])]),
        section("Decided, not built yet").id("not-built").of([
            says("What's decided, and what the app does today."),
            stack().of([
                explained(
                    "What opens from something fades in from it",
                    "A menu, a hover card, the outline's list and a tooltip, which fade out in place. Today each shows and goes at once, except a button's tooltip, which the kit fades. Building it is #2957.",
                ),
                explained(
                    "A dialog fades in as it settles",
                    "It fades out in place, with its dim. Today the kit slides it down from the top of the window on its own timing. Building it is #2957.",
                ),
                explained(
                    "The kit's parts move by these times and curve",
                    "Such as a switch and a progress bar. Today each moves by the kit's own times and curves.",
                ),
                explained(
                    "Waiting is always a task's ring",
                    "Including in a waiting button. Today a waiting button draws the kit's spinner, and the pull request bar a still sign, which #2797 fixes.",
                ),
                explained(
                    "A tooltip and a hover card wait for REST",
                    "Today the kit's tooltips, and GPUI's, wait half a second by their own values. Building it is #3169.",
                ),
                explained(
                    "Each motion uses the duration named for it",
                    "Today dictation's line fades on PANEL, and the room the archive button opens slides on FADE. Building it is #3169.",
                ),
                explained(
                    "A menu moves 4px as it arrives, and a dialog settles 8px",
                    "Neither is confirmed. Each waits to be built and felt in the app.",
                ),
                explained(
                    "Under Reduce Motion, fades still fade",
                    "Today fades show at once, and the iPhone app doesn't read the setting. Building it is #2938.",
                ),
            ]),
        ]),
    ])
}
