// The Motion foundation board: the principles, every duration as `look` holds it, and what's decided but not built
// yet. No duration is written here outside the Decided entries and the list of what isn't built. Both are written by
// hand, and no test checks them.

use board::prelude::*;

// One principle: its name and the reason for it.
fn principle(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

// Something decided that the app doesn't do yet: what was decided, and what the app does today.
fn not_built(decided: &str, today: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(decided).width(440).flex(Flex::None).typeset(Type::Body).ink(Color::text()),
        text(today).width(440).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

pub fn motion() -> Board {
    board("Motion").of([
        says("How Roundhouse moves: the principles, every duration as this checkout draws it, and what's decided but not built yet. There are no open questions."),
        decided(
            "2026-12-02, #3170",
            "The pointer rests for half a second, named REST, before a tooltip or a hover card shows. The wait is defined once. Something that waits only once keeps its own wait.",
        )
        .name("M1 · How long the pointer rests before something shows"),
        decided(
            "2026-11-27, #2940",
            "The kit's own parts use look's motion values, as they use its colours, type and corners. How each part moves is designed separately.",
        )
        .name("M2 · The kit's own motion"),
        decided(
            "2026-12-02, #3168",
            "One curve, ease-out cubic, for anything that goes from one value to another. Every film the owner decided from used it.",
        )
        .name("M3 · One curve"),
        decided(
            "2026-12-02, #3170",
            "Under Reduce Motion, fades still fade in place, because a fade moves nothing across the screen. Things that slide or scroll jump to where they're going.",
        )
        .name("M4 · What Reduce Motion does to fades"),
        decided(
            "2026-12-02, #3170",
            "Each duration is named for what it's for. OPENS, CLOSES, DIALOG_OPENS and DIALOG_CLOSES join PANEL, FADE and SCROLL, so two that take the same time can change separately.",
        )
        .name("M5 · What a duration is named for"),
        decided(
            "2026-12-02, #3170",
            "Something a click opens in the chat opens at once, and the clicked line stays where it is. Growing it open would lay the whole chat out again on every frame.",
        )
        .name("M6 · Whether things in the chat grow open"),
        decided(
            "2026-11-27, #2940",
            "The task's ring is the one sign for waiting, including in a waiting button, where it's as wide as an icon's lines. The kit's spinner isn't used.",
        )
        .name("M7 · One sign for waiting"),
        decided(
            "2026-11-28, #2954",
            "A tooltip arrives like everything else that opens from something: from the thing it describes, or in place when it opens at the pointer. M10 and M13 settled this.",
        )
        .name("M8 · How a tooltip arrives"),
        decided(
            "2026-11-27, #2940",
            "Motion that only a handheld has, such as a sheet coming up from the bottom of the screen, is designed with the handheld's screens.",
        )
        .name("M9 · Motion on a handheld"),
        decided(
            "2026-11-28, #2954",
            "Something that opens from something else fades in while moving a few pixels away from it, like a menu from its button, so it shows where it came from.",
        )
        .name("M10 · How something that opens from something arrives"),
        decided("2026-11-28, #2954", "It fades out where it is and lets the pointer through, because by then the eye is on what's next.").name("M11 · How it goes away"),
        decided("2026-11-28, #2954", "A menu takes 150ms to arrive and 100ms to go, quick enough for something opened many times a day.").name("M12 · How long a menu takes"),
        decided(
            "2026-11-28, #2954",
            "A right-click menu, and a tooltip on a row, a tab or a line, fade in where they open. The pointer already shows where they came from.",
        )
        .name("M13 · How something that opens at the pointer arrives"),
        decided(
            "2026-11-28, #2959",
            "A dialog fades in while settling a few pixels down, and the dim behind it fades in with it. It comes from no button, but it arrives with a little weight.",
        )
        .name("M14 · How a dialog arrives"),
        decided(
            "2026-11-28, #2959",
            "A dialog fades out where it is, along with its dim, and lets the pointer through, because the eye goes to what the dialog did.",
        )
        .name("M15 · How a dialog goes"),
        decided(
            "2026-11-28, #2959",
            "A dialog takes 200ms to arrive and 150ms to go. That's calmer than a menu, because it asks something and opens far less often.",
        )
        .name("M16 · How long a dialog takes"),
        decided(
            "2026-12-02, #3280",
            "Background work moves at one pace, WORKING, 3.6 seconds: the mark in the background, a task's ring and a subagent's robot. It's named for what it shows, as M5 named every duration.",
        )
        .name("F4 · The pace of background work"),
        section("Principles").id("principles").of([
            says("The principles all motion follows."),
            stack().of([
                principle(
                    "Motion shows where something went",
                    "A panel slides out past its edge, a row slides to its new place, and a scroll passes the rows on its way. Things that appear and disappear in place fade.",
                ),
                principle(
                    "Never slow enough to wait for",
                    "Motion is quick. Things that open from something, like a menu, are quicker still, because they're opened many times a day.",
                ),
                principle(
                    "Slows as it arrives",
                    "Everything uses one curve, ease-out cubic, so the start feels like a response and the end feels like settling.",
                ),
                principle(
                    "Continues from where it is",
                    "A motion that's reversed partway doesn't jump. Once it's at rest it asks for no more frames, so an idle window draws nothing.",
                ),
                principle(
                    "Work moves while it's happening",
                    "The status mark's light, a task's ring and a subagent's robot move for as long as the work goes on, and stop when it does.",
                ),
                principle(
                    "Reduce Motion is respected",
                    "With Reduce Motion on, things that slide or scroll jump to where they're going, and the mark, the ring and the robot hold still. Fades still fade, because a fade moves nothing across the screen.",
                ),
                principle(
                    "A little more in the right places",
                    "Motion can be more expressive where it helps. Each such place is designed case by case, with the part it belongs to.",
                ),
            ]),
        ]),
        section("Every duration, and the curve").id("values").of([
            says("Each duration by name, as a bar one pixel long for each millisecond. REST is a wait, so its bar is hollow. WORKING is the time background work takes to go round once. Under them is the one curve everything moves by."),
            frame("durations", values::motions()),
        ]),
        section("Work in motion").id("work").of([
            says("The status mark in each of its states, held still. Its light moves for as long as the work goes on."),
            screen("mark-states").id("marks"),
        ]),
        section("Decided, not built yet").id("not-built").of([
            says("What's decided on the left, and what the app does today on the right."),
            stack().of([
                not_built(
                    "A menu, a hover card, the outline's list and a tooltip fade in from what opened them, and fade out in place.",
                    "Each shows and goes at once. Building it is #2957.",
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
