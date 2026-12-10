// The Colours foundation board: the principles, how each colour is derived, and every colour as the app draws it. No
// colour value is written here outside the Decided entries. The greys, and what each text colour, tint and wash is set
// to, every role and every strength are drawn from `look` as the board is drawn. The colours are shown in use with
// gallery screens and real components. The crop boxes and the Decided entries are written by hand, and no test checks
// them.

use board::prelude::*;

// A headline with the explanation beside it: a principle, or one way a colour is derived.
fn explained(headline: &str, why: &str) -> Part {
    across().gap(Space::Large).align(Align::Start).pad_y(Space::Medium).edge(Color::edge()).sides(Sides::Bottom).of([
        text(headline).width(240).flex(Flex::None).typeset(Type::Body).emphasis(true).ink(Color::text()),
        text(why).width(640).typeset(Type::Body).ink(Color::text_muted()),
    ])
}

pub fn colours() -> Board {
    board("Colours").of([
        says("How Roundhouse uses colour: the principles, how each colour is derived, and every colour as this checkout draws it. There are no open questions."),
        decided(
            "2026-11-26, #2864",
            "Tints come in seven fixed strengths, from XXSoft (6%) to XXStrong (75%). A new tint picks one of the seven.",
        )
        .name("C1 · Strengths"),
        decided("2026-11-26, #2863", "Each Dark+ colour is a separate role. Plain code uses the normal text colour.").name("C2 · Code"),
        decided("2026-11-26, #2862", "An open pull request uses the app's green, not GitHub's, so the app has a single green.").name("C3 · Greens"),
        decided(
            "2026-11-26, #2884",
            "Removed row_hover, which nothing drew. Renamed menu_hover to inline_code, after what it's used for. Outline rows get the same hover wash as every other row.",
        )
        .name("C4 · Names"),
        decided(
            "2026-11-26, #2885",
            "Roles that look the same but mean different things stay separate. Their shared colour is defined once, so they change together until one needs a different colour.",
        )
        .name("C5 · Shared colours"),
        decided(
            "2026-11-26, #2886",
            "Coloured words, such as red error text and syntax colours, don't have to meet the contrast targets.",
        )
        .name("C6 · Coloured words"),
        decided(
            "2026-11-26, #2886",
            "A row pressed by touch gets the same wash as a row pressed with the pointer: the text colour at 12%.",
        )
        .name("C7 · Press under touch"),
        decided(
            "2026-11-26, #2887",
            "The main button is derived like text, at contrasts 97 (rest), 107 (hover) and 83 (pressed). The brand tints are copper blended toward the text colour, at contrasts 58 (link), 69 (link hover) and 72 (current tab).",
        )
        .name("C8 · Made colours"),
        decided(
            "2026-11-26, #2891",
            "The dim behind a dialog is the shadow colour at XStrong. A scrollbar thumb is the text colour at Soft, and at Medium on hover. So every see-through colour uses one of the seven strengths.",
        )
        .name("C9 · See-through colours"),
        decided(
            "2026-11-26, #2891",
            "A filled button gets lighter on hover and darker when pressed, like the main button. Hover adds the text colour at XXSoft, and pressed adds the pane colour at Soft.",
        )
        .name("C10 · Filled buttons"),
        decided(
            "2026-12-02, #3280",
            "A label keeps the colour its maker gave it, adjusted to a lightness of 72 to 82% and a saturation of at most 75%, so it stays readable on the pane. It isn't a role, and look.md describes it next to file icons.",
        )
        .name("F6 · A label's colour"),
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
                    "Status colours only mean status",
                    "Copper is the brand colour and never a status. File icons are coloured, but they only appear where a status never does. So a status colour can't be mistaken for anything else.",
                ),
                explained(
                    "Familiar where people know it",
                    "Diffs, code and pull requests use the colours people already know from review tools, the Dark+ theme and GitHub. The one exception is green, where the app has one green for everything.",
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
        section("In use").id("use").of([
            says("The colours in one window and on one iPhone screen, then the two principles that are easiest to judge up close."),
            part("At a desk").id("desk").of([
                says("The pane, the sidebar, and inset things like the composer and the code block. The prompt bubble is the copper wash, and the current tab's line is pale copper. The pull request bar at the top right is the app's green."),
                screen("cache-expiring").id("window").window(),
            ]),
            part("On an iPhone").id("iphone").of([says("The same roles on an iPhone."), screen("phone/chat").id("phone-chat")]),
            part("Status colours only mean status").id("status").of([
                says("Amber marks a card that needs you, and red marks where the agent stopped short. Neither colour is used for anything else."),
                screen("card-kinds").id("needs-and-stopped").cut(372, 150, 536, 340),
            ]),
            part("Familiar where people know it").id("familiar").of([
                says("Diffs use the green and red that review tools use. A pull request's state uses GitHub's colours. Open is the exception: it uses the app's green, so the app has a single green."),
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
            ]),
        ]),
    ])
}
