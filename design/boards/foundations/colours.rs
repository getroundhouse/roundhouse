// The Colours foundation board: the principles, how each colour is derived, and every colour as the app draws it. No
// colour value is written here. The greys, and what each text colour, tint and wash is set to, every role and every
// strength are drawn from `look` as the board is drawn. Two principles are shown with gallery screens and real
// components. The crop boxes are written by hand, and no test checks them.

use board::prelude::*;

pub fn colours() -> Board {
    board("Colours").status(Status::Ready).of([
        says("How Roundhouse uses colour: the principles, how each colour is derived, and every colour as this checkout draws it. There are no open questions."),
        section("Principles").id("approach").of([
            says("The principles every colour follows."),
            stack().of([
                explained(
                    "Each colour means one thing",
                    "Every colour is used through a named role that says what it's for, so it means the same thing everywhere. Two roles can share a colour today, like the amber for approvals and for warnings, and still change separately later.",
                ),
                explained(
                    "A calm, warm, dark field",
                    "The greys are near-black with a slight tint of the brand's copper, so the app reads as one calm surface with a few raised things on it. There's only a dark theme. A light theme would give the same roles a second set of values.",
                ),
                explained(
                    "Lighter than what it's on",
                    "What's set into a surface, or opens over it, is lighter than it and never darker: the composer on the pane, a menu over a chat, a list in a dialog. A dialog is the pane's colour, so the same holds inside it. What opens over the rest is a darker grey than what's raised where it sits, since a large area of a light warm grey reads as brown.",
                ),
                explained(
                    "Status colours only mean status",
                    "Copper is the brand colour and never a status. File icons are coloured, but they only appear where a status never does. So a status colour can't be mistaken for anything else. Amber marks a card that needs you, and red marks where the agent stopped short.",
                )
                .of([screen("card-kinds").id("needs-and-stopped").cut(372, 150, 536, 340)]),
                explained(
                    "Familiar where people know it",
                    "Diffs, code and pull requests use the colours people already know from review tools, the Dark+ theme and GitHub. There are two exceptions. The app has one green for everything, so an open pull request uses the app's green rather than GitHub's. And plain code is the app's text colour rather than Dark+'s, so it's as warm as the words around it.",
                )
                .of([across().align(Align::Start).gap(Space::XLarge).of([
                    screen("diff").id("diff").cut(0, 84, 598, 180),
                    across().gap(Space::Small).of([
                        frame("pr-open", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1021").state(PullRequestState::Open)),
                        frame("pr-merged", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1024").state(PullRequestState::Merged)),
                        frame("pr-closed", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1025").state(PullRequestState::Closed)),
                        frame("pr-draft", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1022").state(PullRequestState::Draft)),
                        frame("pr-queued", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1023").state(PullRequestState::Queued)),
                    ]),
                ])]),
                explained(
                    "Two edges",
                    "A thin edge separates, around a card, along a header or between rows. Something to use, such as the composer, a field or a button that opens something, has a lighter edge, so it reads as something to use rather than as a line between two things.",
                ),
                explained(
                    "One soft shadow",
                    "Only what opens over the rest, such as a menu, a hover card or a dialog, has a shadow, and it's always the same one.",
                )
                .of([frame("shadow", values::shadow())]),
                explained(
                    "Steps, not one-offs",
                    "Colours come from a few scales. The greys are even steps of one ramp, text colours are set to contrast targets measured with APCA, and see-through colours use one of seven strengths. A new colour is a choice from a scale, not a new value.",
                ),
            ]),
        ]),
        section("How each colour is derived").id("made").of([
            says("Every role is derived in one of five ways, so retuning the palette means changing one number. Under the five are the greys with the roles at each step, and the number each text colour, tint and wash is set to. Both are drawn from the code as this checkout has it."),
            stack().of([
                explained(
                    "Greys from one ramp",
                    "The greys are even steps of lightness, from the pane (darkest) to the edge of a control (lightest). All have the brand's hue, at a chroma low enough to read as warm grey. Only the steps in use have names.",
                ),
                explained(
                    "Text, by contrast against the pane",
                    "Text colours continue past the lightest grey, on the same hue. Each is set to a contrast against the pane, measured with APCA, which judges dark colours as the eye does where WCAG 2's ratio doesn't. Body text is set where it reads best, muted text at the least for text that's read, and faint text at the least for any text. The main button is made the same way and is lighter than body text.",
                ),
                explained(
                    "A coloured word isn't held to a contrast",
                    "An error's red and code's colours are chosen for what they mean, so some read below muted text.",
                ),
                explained(
                    "Copper blended toward the text colour",
                    "Links and the current tab's line are copper blended toward the text colour, just far enough to reach a contrast against the pane. Because they start from copper, they change when the brand does.",
                ),
                explained(
                    "Copper washed over the pane",
                    "A prompt's bubble is a thin wash of copper over the pane, which makes your prompts easy to find when scrolling.",
                ),
                explained(
                    "Fixed colours",
                    "The rest are fixed values: the brand copper, the three status colours, GitHub's pull request colours, Dark+'s syntax colours and the Windows close button. Each is either a colour people already know or one that no scale would fit. They're among every colour, below.",
                ),
            ]),
            part("The greys, from the darkest").id("ramp").of([frame("greys", values::greys())]),
            part("What each text colour, tint and wash is set to").id("set-to").of([frame("made-colours", values::made_colours())]),
        ]),
        section("Every colour and strength").id("values").of([
            says("Every role by name, grouped by what it's for, and the seven strengths, each over five roles."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([frame("roles", values::colours()), frame("strengths", values::strengths())]),
        ]),
    ])
}
