// The Motion foundation board: the principles, every duration as `look` holds it, and what's decided but not built
// yet. No duration is written here outside the list of what isn't built, which is written by hand, and no test checks
// it.

use board::prelude::*;

// Something decided that the app doesn't do yet: what was decided, and what the app does today.
fn not_built(decided: &str, today: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(decided).width(440).flex(Flex::None).typeset(Type::Body).ink(Color::text()),
        text(today).width(440).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

pub fn motion() -> Board {
    board("Motion").status(Status::Ready).of([
        says("How Roundhouse moves: the principles, every duration as this checkout draws it, and what's decided but not built yet. There are no open questions."),
        section("Principles").id("principles").of([
            says("The principles all motion follows."),
            stack().of([
                explained(
                    "Motion shows where something went",
                    "A panel slides out past its edge, a row slides to its new place, and a scroll passes the rows on its way. Things that appear and disappear in place fade.",
                ),
                explained(
                    "Never slow enough to wait for",
                    "Motion is quick. Things that open from something, like a menu, are quicker still, because they're opened many times a day.",
                ),
                explained(
                    "Slows as it arrives",
                    "Everything uses one curve, ease-out cubic, so the start feels like a response and the end feels like settling.",
                ),
                explained(
                    "Continues from where it is",
                    "A motion that's reversed partway doesn't jump. Once it's at rest it asks for no more frames, so an idle window draws nothing.",
                ),
                explained(
                    "Work moves while it's happening",
                    "The status mark's light, a task's ring and a subagent's robot move for as long as the work goes on, and stop when it does. The status mark is shown in each of its states, held still.",
                )
                .of([screen("mark-states").id("marks")]),
                explained(
                    "What follows a pointer goes by the pointer",
                    "A list scrolling on under a drag, or anything else that follows a pointer or a finger, moves with it rather than by a time.",
                ),
                explained(
                    "What goes lets the pointer through",
                    "A menu, a tooltip or a dialog that's going no longer catches the pointer, since the eye has already moved on to what it did.",
                ),
                explained(
                    "What opens at the pointer fades in where it opens",
                    "A right-click menu, or a tooltip on a row, has nothing else to come from, and the pointer already shows where it came from.",
                ),
                explained(
                    "What a click opens in the chat is open at once",
                    "A call's block or a thought opens without growing, and the line clicked stays where it is, since a row that grew would lay the whole chat out again on every frame.",
                ),
                explained(
                    "The same at both reaches",
                    "A handheld's own motion, such as a sheet coming up from the bottom, is designed with its screens.",
                ),
                explained("Each time is named for what it's for", "So two motions that take the same time today can change apart."),
                explained(
                    "Reduce Motion is respected",
                    "With Reduce Motion on, things that slide or scroll jump to where they're going, and the mark, the ring and the robot hold still. Fades still fade, because a fade moves nothing across the screen.",
                ),
                explained(
                    "A little more in the right places",
                    "Motion can be more expressive where it helps. Each such place is designed case by case, with the part it belongs to.",
                ),
            ]),
        ]),
        section("Every duration, and the curve").id("values").of([
            says("Each duration by name, as a bar one pixel long for each millisecond. REST is a wait, so its bar is hollow. WORKING is the time background work takes to go round once. Under them is the one curve everything moves by."),
            frame("durations", values::motions()),
        ]),
        section("Decided, not built yet").id("not-built").of([
            says("What's decided on the left, and what the app does today on the right."),
            stack().of([
                not_built(
                    "A menu, a hover card, the outline's list and a tooltip fade in from what opened them, and fade out in place.",
                    "Each shows and goes at once, except a button's tooltip, which the kit fades. Building it is #2957.",
                ),
                not_built(
                    "A dialog fades in while settling down, and fades out in place, with its dim.",
                    "The kit slides it down from the top of the window on its own timing. Building it is #2957.",
                ),
                not_built(
                    "The kit's own parts, such as a switch and a progress bar, move by the foundation's durations and curve.",
                    "Each moves by the kit's own times and curves.",
                ),
                not_built(
                    "Waiting is always the task's ring, including in a waiting button.",
                    "A waiting button draws the kit's spinner. The pull request bar draws a still sign, which #2797 fixes.",
                ),
                not_built(
                    "A tooltip and a hover card wait for REST.",
                    "The kit's tooltips, and GPUI's, wait half a second by their own values. Building it is #3169.",
                ),
                not_built(
                    "Each motion uses the duration named for it.",
                    "Dictation's line fades on PANEL, and the room the archive button opens slides on FADE. Building it is #3169.",
                ),
                not_built(
                    "How far a menu moves as it arrives, 4px, and how far a dialog settles, 8px.",
                    "Neither is confirmed. Each waits to be built and felt in the app.",
                ),
                not_built(
                    "Under Reduce Motion, fades still fade.",
                    "Fades show at once, and the iPhone app doesn't read the setting. Building it is #2938.",
                ),
            ]),
        ]),
    ])
}
