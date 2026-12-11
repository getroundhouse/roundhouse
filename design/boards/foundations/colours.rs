// The Colours foundation board: the principles, how each colour is derived, and every colour as the app draws it. No
// colour value is written here. The greys, and what each text colour, tint and wash is set to, every role and every
// strength are drawn from `look` as the board is drawn. Two principles are shown with gallery screens and real
// components. The crop boxes are written by hand, and no test checks them.

use board::prelude::*;

// A headline with the explanation beside it: a principle, or one way a colour is derived.
fn explained(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

// A principle with a picture of it under it, for one that can't be seen in the values.
fn shown(headline: &str, why: &str, picture: Part) -> Part {
    stack().gap(Space::Medium).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        across().gap(Space::Large).align(Align::Start).of([
            text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
            text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
        ]),
        picture,
    ])
}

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
                shown(
                    "Status colours only mean status",
                    "Copper is the brand colour and never a status. File icons are coloured, but they only appear where a status never does. So a status colour can't be mistaken for anything else. Amber marks a card that needs you, and red marks where the agent stopped short.",
                    screen("card-kinds").id("needs-and-stopped").cut(372, 150, 536, 340),
                ),
                shown(
                    "Familiar where people know it",
                    "Diffs, code and pull requests use the colours people already know from review tools, the Dark+ theme and GitHub. The one exception is green, where the app has one green for everything, so an open pull request uses the app's green rather than GitHub's.",
                    across().align(Align::Start).gap(Space::XLarge).of([
                        screen("diff").id("diff").cut(0, 84, 598, 180),
                        across().gap(Space::Small).of([
                            frame("pr-open", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1021").state(PullRequestState::Open)),
                            frame("pr-merged", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1024").state(PullRequestState::Merged)),
                            frame("pr-closed", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1025").state(PullRequestState::Closed)),
                            frame("pr-draft", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1022").state(PullRequestState::Draft)),
                            frame("pr-queued", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1023").state(PullRequestState::Queued)),
                        ]),
                    ]),
                ),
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
                    "Text colours continue past the lightest grey, on the same hue. Each is set to a contrast against the pane, measured with APCA. The main button is made the same way and is lighter than body text.",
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
            says("Every role by name, grouped as in the spec, and the seven strengths, each over five roles."),
            across()
                .align(Align::Start)
                .gap(Space::XXLarge)
                .of([frame("roles", values::colours()), frame("strengths", values::strengths())]),
        ]),
    ])
}
