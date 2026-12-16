// The Surfaces foundation pairs colours with the shape, emphasis and response of what they cover. Each sample draws
// the proposed roles in look. The gallery pictures on Colours show the palette in use before this change.

use board::prelude::*;

fn hierarchy(_: Reach) -> Part {
    stack().align(Align::Start).gap(Space::Medium).of([
        across().align(Align::Center).gap(Space::Small).of([
            frame("cancel", look::button("cancel", ButtonKind::Edged, ControlSize::Regular, "Cancel")),
            frame(
                "create",
                look::on_boards::main_action(look::button("create", ButtonKind::Main, ControlSize::Regular, "Create").icon(Lucide::Plus)),
            ),
        ]),
        across().align(Align::Center).gap(Space::Small).of([
            frame("attach", look::button("attach", ButtonKind::Quiet, ControlSize::Regular, "Attach").icon(Lucide::Paperclip)),
            frame(
                "send",
                look::on_boards::main_action(look::icon_button("send", ButtonKind::Main, ControlSize::Regular, Lucide::ArrowUp).accessibility_label("Send")),
            ),
        ]),
    ])
}

fn samples(_: Reach) -> Part {
    stack().width(300).align(Align::Start).gap(Space::Medium).of([
        frame(
            "prompt",
            transcript::on_boards::quiet_prompt("Could you keep the filters next to search when the window gets narrower?"),
        ),
        frame(
            "panel",
            look::on_boards::panel(
                look::card(CardKind::InPlace, CardWidth::Small)
                    .heading(look::card_heading("Update ready"))
                    .child(look::on_boards::main_action(
                        look::button("restart", ButtonKind::Main, ControlSize::Regular, "Restart to update").full_width(),
                    )),
            ),
        ),
    ])
}

fn choices(_: Combination) -> Part {
    stack().width(260).of([frame("choices", look::on_boards::choice_values())])
}

fn request(_: Reach) -> Part {
    stack().width(320).of([frame("plan", transcript::on_boards::entry(transcript::on_boards::Entry::Plan))])
}

fn meaning(_: Reach) -> Part {
    across().align(Align::Center).gap(Space::Large).of([
        frame("open", look::chip(ChipKind::PullRequest, ChipSize::Regular, "#1158").state(PullRequestState::Open)),
        frame("remove", look::button("remove", ButtonKind::Removes, ControlSize::Regular, "Disconnect")),
    ])
}

fn states(_: Combination) -> Part {
    frame("response", look::on_boards::action_values())
}

fn fields(_: Reach) -> Part {
    stack().width(288).of([frame("field-focus", look::on_boards::field_focus())])
}

pub fn surfaces() -> Board {
    board("Surfaces").status(Status::ReadyForReview).of([
        says("Most of a window is for reading. A little warmth picks out what you wrote and a stronger copper shows what you can do next."),
        decided(
            "2026-12-15",
            "Lighter copper. The words on Restart to update read more clearly on hover and still look warm. Keep the fill and the fine line as they were.",
        )
        .name("Q1 · Main action contrast"),
        decided(
            "2026-12-15",
            "A · Soft copper. The edge keeps the active field easy to find among other fields without drawing attention away from the words.",
        )
        .name("Q2 · Field focus"),
        decided(
            "2026-12-15",
            "Use Medium padding on both sides of regular and large boxed fields. This leaves room around the selection and keeps the text aligned across field sizes.",
        )
        .name("Q3 · Field padding"),
        section("What stands out").id("hierarchy").of([stack().of([
            explained(
                "Start with space",
                "Keep related tools close. Leave a larger gap before the next group. Give a search field an edge and let the filters beside it sit directly on the bar.",
            ),
            explained(
                "One main action in a group",
                "Give Cancel an edge and let Attach sit on the pane. Use copper and medium lettering for the main action. A Send arrow takes the same colour as a label.",
            )
            .of([each(Reach::ALL).draws(hierarchy)]),
            explained(
                "A large area needs less colour",
                "Set a prompt in body text on a trace of copper. Let the wash end at the corners. A panel that stays in place has a warm grey fill and one thin edge. Its action stands out even at full width.",
            )
            .of([each(Reach::ALL).draws(samples)]),
            explained(
                "Only a floating surface casts a shadow",
                "The shadow under a menu shows that it overlaps the work. Panels and controls keep a flat fill, with any edge drawn inside.",
            )
            .of([frame("over", values::shadow())]),
        ])]),
        section("What responds").id("response").of([stack().of([
            explained(
                "A request keeps the card neutral",
                "Plans, questions and goals share the transcript's inset fill and thin edge. The small copper icon picks out a request. Review plan opens the document in its own tab, where you can approve it.",
            )
            .of([each(Reach::ALL).draws(request)]),
            explained(
                "A press changes the fill at once",
                "Lighten on hover and darken on press. Touch skips hover. Keep the edge and label still. Release or cancel returns to hover under a pointer and to rest elsewhere.",
            )
            .of([each([Combination::COMPUTER, Combination::PHONE]).draws(states)]),
            explained(
                "Focus has its own line",
                "A solid copper outline shows which button or row the keyboard acts on. It moves independently of the pointer and takes the place of the faint inner edge on a main action.",
            ),
            explained(
                "A softer edge where you type",
                "A focused text field takes a soft copper edge. Keep the caret full copper and the selection unchanged. The name has focus here and the search below it is idle.",
            )
            .of([each(Reach::ALL).draws(fields)]),
            explained(
                "Centre the line in a field",
                "In a boxed field, centre one line of text with its selection and caret. Set its height from the type so a taller control adds space around the selection. Keep Medium space at the sides of regular and large fields.",
            ),
            explained(
                "A choice stays visible",
                "A neutral wash grows stronger from hover to chosen to pressed. A check stays visible through the press. Keyboard focus can share a row with a choice. Selecting text and finding a match keep their own colours.",
            )
            .of([each([Combination::COMPUTER, Combination::PHONE]).draws(choices)]),
            explained(
                "An unavailable action steps back",
                "Lose the copper fill and the response to hover or press. If work is already under way, hold the space for progress. Keep any explanation beside the control legible.",
            ),
            explained(
                "Keep the meaning of a colour",
                "A pull request keeps its state colour. Red marks a failure or removal. A light fill still needs dark lettering when it takes the place of the main action.",
            )
            .of([each(Reach::ALL).draws(meaning)]),
        ])]),
        section("How the colours are made").id("recipes").of([stack().of([
            explained(
                "Start with the greys on Colours",
                "The pane is the ground. The sidebar sits one step up. An inset holds writing and an overlay opens over the page. For a stationary panel, blend inset at XStrong over raised. Keep raised for small pieces such as a pill or a file header.",
            ),
            explained(
                "Two amounts of copper",
                "For a prompt, lay brand at XSoft over pane. For the main action, lay brand at Strong over inset. Use the resulting solid colour so the action looks the same on a pane, a panel or a transcript card.",
            ),
            explained(
                "The edge of a focused field",
                "Blend brand at XXStrong over control_edge to make field_focus. It replaces the existing edge at the same width.",
            ),
            explained(
                "Measure on the lightest fill",
                "Hover adds text at XXSoft to the main fill. Press adds pane at Soft to the resting fill. Lighten copper towards text until the label reaches Lc 70 on hover. For the inside line, stop at Lc 60 and apply Medium strength. Keep both colours steady as the fill changes.",
            ),
            explained(
                "Separate light and dark ink",
                "Use on_main for the words, arrow and Stop square on copper. A checked box takes the neutral colour of text_muted. Use on_light, the colour of inset, for the check and for lettering on warnings and solid status fills.",
            ),
        ])]),
        section("Surface colours").id("values").of([
            says("The proposed roles beside the ones they build on. The last pair of digits on a translucent colour gives its opacity."),
            frame("colours", look::on_boards::surface_values()),
        ]),
    ])
}
