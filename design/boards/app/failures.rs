// Each scene shows a failure in its window. The rail records what's been decided about each one.

use board::prelude::*;

// One failure in its window: its name, when it happens and what says it, over the whole window.
fn case(id: &str, name: &str, when: &str, how: &str, window: Part) -> Part {
    stack().id(id).gap(Space::Medium).of([
        text(name).typeset(Type::PageTitle).ink(Color::text()),
        stack()
            .gap(Space::XSmall)
            .of([text(when).typeset(Type::Body).ink(Color::text()), text(how).typeset(Type::Body).ink(Color::text_muted())]),
        window,
    ])
}

pub fn failures() -> Board {
    board("Where the app says something went wrong").of([
        says("Nine failures, each ringed in the window where it appears."),
        decided(
            "2026-12-08",
            "In red, with the crossed circle, since what was turned on doesn't work. A Mac that can't run dictation stays amber, since nothing was tried.",
        )
        .name("Dictation's model, or the voice, that couldn't be downloaded"),
        section("In the chat").id("chat").of([
            says("Five in a turn and one during workspace setup."),
            grid(2).gap(Space::XXLarge).of([
                case(
                    "retrying",
                    "1 · Trying a request again",
                    "Nothing has failed yet: the agent's request is being tried again.",
                    "Muted words on the working line, with no colour, no icon and nothing to press.",
                    scene("retrying").window().ring(608, 273, 320, 20),
                ),
                case(
                    "call",
                    "2 · A call failed",
                    "One step failed and the agent went on. Here it happens twice in one turn.",
                    "A red line under the call: the crossed circle, Error, and the start of why. Here each is open, with all of why under it.",
                    scene("tool-failures").window().ring(608, 190, 850, 114).ring(608, 526, 850, 114),
                ),
                case(
                    "compaction",
                    "3 · A compaction failed",
                    "One step failed, and the chat can go on.",
                    "Red words alone, after the turn's end, with no icon and nothing to press.",
                    scene("compaction-failed").window().ring(608, 637, 462, 22),
                ),
                case(
                    "request",
                    "4 · A request failed",
                    "The agent stopped short and waits on you.",
                    "A red card where it stopped: the crossed circle, what failed, why, and Retry.",
                    scene("request-failed").window().ring(608, 346, 850, 104),
                ),
                case(
                    "six",
                    "5 · The same failure six times in a row",
                    "The agent stopped short, six times running.",
                    "The same red card, with a count beside its heading and a line for each try.",
                    scene("request-failed-six-times").window().ring(608, 428, 850, 238),
                ),
                case(
                    "setup",
                    "6 · Setup failed",
                    "The agent can start, but it may be missing files or tools.",
                    "An amber warning sign on the setup line, with Hide log and Run again.",
                    scene("setup-failed").window().ring(318, 96, 270, 24),
                ),
            ]),
        ]),
        section("Outside the chat").id("outside").of([
            says("Three, one in a dialog and two in Settings."),
            grid(2).gap(Space::XXLarge).of([
                case(
                    "add",
                    "7 · Add project refused",
                    "What you asked the dialog for didn't happen.",
                    "A red banner over the dialog's buttons, with the crossed circle and nothing to press.",
                    scene("add-project-failed").window().ring(429, 614, 462, 53),
                ),
                case(
                    "dictation",
                    "8 · Dictation's model couldn't be downloaded",
                    "What you turned on doesn't work yet.",
                    "A box under the setting, with the crossed circle in red, why, and Retry.",
                    scene("settings-dictation-failed").window().ring(322, 237, 966, 44),
                ),
                case(
                    "voice",
                    "9 · The voice couldn't be downloaded",
                    "What you turned on doesn't work yet.",
                    "The same box under Speech, lower on the same page, with the crossed circle in red, why, and Retry.",
                    scene("settings-voice-failed").window().ring(322, 658, 966, 44),
                ),
            ]),
        ]),
    ])
}
