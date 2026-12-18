// The Colours foundation board: the principles, how each colour is made, and every colour as the app draws it. No
// colour value is written here. The greys, what each text colour, tint and wash is set to, every role and every
// strength are drawn from `look` as the board is drawn. Scenes and components show the colours in use.

use board::prelude::*;

fn field(kind: FieldKind, state: Variant<look::on_boards::FieldState>) -> Part {
    stack().width(184).of([frame("field", look::on_boards::field_sample(kind, ControlSize::Regular, state.value()))])
}

// A pull request's chip in each state, in GitHub's colours but the open one, which is the app's green.
fn pull_requests() -> Part {
    across().gap(Space::Small).of([
        frame("pr-open", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1021").state(PullRequestState::Open)),
        frame("pr-merged", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1024").state(PullRequestState::Merged)),
        frame("pr-closed", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1025").state(PullRequestState::Closed)),
        frame("pr-draft", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1022").state(PullRequestState::Draft)),
        frame("pr-queued", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1023").state(PullRequestState::Queued)),
    ])
}

pub fn colours() -> Board {
    board("Colours").status(Status::Ready).of([
        says("The palette in use, how it is made and where each colour belongs. Surfaces shows the proposed changes together, including the new prompt and action colours."),
        section("Principles").id("approach").of([stack().of([
            explained(
                "Each colour means one thing",
                "Everything takes its colour by a role that says what it's for. Two roles can share a value today, like the amber of reminders and warnings, and change apart later.",
            ),
            explained(
                "A calm, warm, dark field",
                "Near-black greys with a little of the brand's copper, so the app is one calm surface with a few things raised on it. It's dark only.",
            ),
            explained(
                "Lighter inside a surface",
                "A distinct inner surface is lighter than its container. Neighbouring panes can differ in either direction. A menu keeps one fill as it crosses darker and lighter backgrounds.",
            )
            .of([scene("model-picker").id("over").cut(30, 0, 300, 230)]),
            explained(
                "Status colours only mean status",
                "Amber draws attention to something that needs you. Red marks where the agent stopped short. In the transcript, the shape of a copper icon tells you what the agent is asking.",
            ),
            explained(
                "Familiar where people know it",
                "Diffs, code and pull requests take the colours people know from review tools, the Dark+ theme and GitHub. Where the app already has a colour for the same thing, such as its green, it uses that.",
            )
            .of([scene("diff").id("diff").cut(0, 162, 560, 102), pull_requests()]),
            explained(
                "Dividers and outlines",
                "One thin edge separates adjacent panes. Soften that edge around a stationary panel. A control such as a text field has a lighter outline.",
            )
            .of([each(FieldKind::ALL)
                .down(variants([look::on_boards::FieldState::Empty, look::on_boards::FieldState::Filled]))
                .draws(field)
                .id("edges")]),
            explained("One soft shadow", "Only what opens over the rest has a shadow, and it's always the same one.").of([frame("shadow", values::shadow())]),
        ])]),
        section("Ink and fill").id("surfaces").of([
            says("For review with Surfaces."),
            stack().of([
                explained(
                    "Choose the fill by how much it covers",
                    "Keep the pane clear for reading. A status sits two grey steps above its page or sidebar. A panel for a separate choice sits between over and raised. Save raised for small pieces. A prompt needs less copper than the action beside it because it covers more of the window.",
                ),
                explained(
                    "A small mark can carry the reminder",
                    "When a question waiting for you scrolls out of sight, an amber icon above the composer points you back to it. The question and the reminder both keep the neutral fill of a transcript card.",
                )
                .of([scene("phone/questions-further-up").id("reminder").cut(4, 650, 394, 81)]),
                explained(
                    "Choose the ink on its own ground",
                    "A tint that reads on the pane can fade into a lighter control. Measure on the lightest state of a dark fill, then keep the same ink through the press. Light fills still take dark ink. Surfaces shows the measured pairs.",
                ),
                explained(
                    "Give each role its own name",
                    "The main action, a checked box and a warning can change independently. Keep the indicator neutral, the action copper and the warning amber. A row stays neutral even when chosen.",
                ),
            ]),
        ]),
        section("How each colour is made").id("made").of([
            says("Colours come from a few scales, so a new colour is a choice from one, and retuning the palette means changing one number. What's drawn here is read from the code."),
            stack().of([
                explained(
                    "Greys from one ramp",
                    "Even steps of lightness at the brand's hue, from the pane, the darkest, to a control's edge. Only the steps in use have names.",
                )
                .of([frame("greys", values::greys())]),
                explained(
                    "Text, by contrast against the pane",
                    "Text carries on past the lightest grey, each colour set to a contrast against the pane, measured with APCA. Body text is where it reads best, muted text the least for reading, and faint text the least for any text.",
                )
                .of([frame("text-colours", values::text_colours())]),
                explained(
                    "Copper blended toward the text",
                    "Links and the current tab's line are copper, blended toward the text colour just far enough to reach a contrast, so they follow the brand.",
                )
                .of([frame("tints", values::tints())]),
                explained(
                    "The prompt in use",
                    "The chat shows the current wash over the pane. Surfaces shows the lighter touch proposed for long prompts.",
                )
                .of([scene("conversation").id("prompt").cut(420, 82, 440, 80), frame("washes", values::washes())]),
                explained(
                    "Fixed colours",
                    "Copper, the status colours, GitHub's and Dark+'s colours and the Windows close button are values people know, or that no scale fits. None is held to a contrast, so an error's red can read below muted text.",
                ),
            ]),
        ]),
        section("Every colour").id("values").of([stack().of([
            explained("Every role, by what it's for", "Grouped by what they're for, each with its value.").of([frame("roles", values::colours())]),
            explained("Seven strengths", "A see-through colour takes one of them, drawn here over five roles.").of([frame("strengths", values::strengths())]),
        ])]),
    ])
}
