// Buttons keep their shape through a press. The fill and ink depend on the action.
use board::prelude::*;
use look::on_boards::{ButtonState, PreviewState};

fn sizes(size: ControlSize, kind: ButtonKind, _: Reach) -> Part {
    across().of([frame("size", look::on_boards::button_sample(kind, size, ButtonState::Rest))])
}

fn sample(id: &'static str, state: Variant<ButtonState>, kind: ButtonKind) -> Part {
    across().of([frame(id, look::on_boards::button_sample(kind, ControlSize::Regular, state.value()))])
}

fn desk(value: Variant<ButtonState>, kind: ButtonKind, _: Combination) -> Part {
    sample("pointer", value, kind)
}

fn phone(value: Variant<ButtonState>, kind: ButtonKind, _: Combination) -> Part {
    sample("touch", value, kind)
}

fn shapes(size: ControlSize, _: Reach) -> Part {
    across().align(Align::Center).gap(Space::Small).of([
        frame("create", look::button("create", ButtonKind::Main, size, "Create").icon(Lucide::Plus)),
        frame("send", look::icon_button("send", ButtonKind::Main, size, Lucide::ArrowUp).accessibility_label("Send")),
        frame("stop", look::on_boards::stop(size)),
    ])
}

fn work(value: Work) -> Part {
    across().of([frame("status", look::button("status", ButtonKind::Main, ControlSize::Regular, "View PR").of_work(value))])
}

fn status_action(state: Variant<ButtonState>, size: ControlSize, _: Combination) -> Part {
    across().of([frame("approval", look::on_boards::status_action(size, state.value()))])
}

fn icon_buttons() -> Part {
    section("Icon buttons in context").id("icon-buttons").of([stack().of([
        explained(
            "Size follows scope",
            "Use a Small target for actions on one item, such as Copy prompt, Remove image and Dismiss error. Use Regular for navigation across a pane, such as Jump to latest.",
        ),
        explained(
            "Background follows context",
            "Start with the surface behind the icon. A cutout in the pane colour separates Copy from the prompt bubble. A border keeps Jump to latest visible over scrolling text.",
        )
        .of([across().align(Align::Start).gap(Space::XLarge).of([
            part("Copy prompt").of([scene("copy-prompt-above-code").cut(586, 0, 300, 112)]),
            part("Jump to latest").of([scene("latest-button").cut(0, 0, 300, 112)]),
        ])]),
    ])])
}

fn preview(state: Variant<PreviewState>, _: Combination) -> Part {
    across().of([frame("preview", look::on_boards::preview_sample(state.value()))])
}

pub fn buttons() -> Board {
    board("Buttons").status(Status::Ready).of([
        says("Choose the strongest action in a group first. Give the other actions enough weight to find them on a second look."),
        section("What the action does").id("roles").of([stack().of([
            explained(
                "One copper action",
                "Use Main to advance. Edged sits beside it for an alternative. Outlined opens a destination or menu. Red is for removing something you can’t recover here.",
            ),
            explained(
                "Three strengths without an edge",
                "Use Borderless for a tool, Quiet among other controls and Faint for an occasional action beside a heading. Small fits a line, Regular fits a bar and Large fits a dialog.",
            )
            .of([each(ControlSize::ALL).down(ButtonKind::ALL).again(Reach::ALL).draws(sizes)]),
            explained(
                "When a status offers an action",
                "Use copper when a pending step needs someone’s attention and they can act on it here. The label and arrow form one borderless button that reopens the approval page. Keep the usual padding for its size. A status like “Signed in” stays plain.",
            )
            .id("status-action")
            .of([
                each(variants([ButtonState::Rest, ButtonState::Hover, ButtonState::Pressed, ButtonState::Focus]))
                    .down([ControlSize::Regular, ControlSize::Small])
                    .again([Combination::COMPUTER])
                    .draws(status_action),
                each(variants([ButtonState::Rest, ButtonState::Pressed]))
                    .down([ControlSize::Regular, ControlSize::Small])
                    .again([Combination::PHONE])
                    .draws(status_action),
            ]),
            explained(
                "With or without words",
                "An icon beside a label shares its colour. Send and Stop use the same square so the composer stays still when work starts.",
            )
            .of([each(ControlSize::ALL).down(Reach::ALL).draws(shapes)]),
        ])]),
        icon_buttons(),
        section("Compact icon buttons").id("remove-image").of([
            says("A file chip gives its × a clear background. Over an image the × needs a solid fill. When a full button would hide useful content, draw a 20 px square with 6 px corners inside the standard Small target."),
            explained(
                "Pointer and keyboard",
                "On a draft image, show the × at the top right on hover or keyboard focus. Only the visible square lights up. Keep the 24 px target clear of the next image.",
            )
            .of([each(variants([
                PreviewState::Rest,
                PreviewState::OverImage,
                PreviewState::OverButton,
                PreviewState::Pressed,
                PreviewState::Focus,
            ]))
            .down([Combination::COMPUTER])
            .draws(preview)]),
            explained(
                "Touch",
                "Keep the × visible. Center it on the right edge of the image so a narrow screenshot stays recognizable. Leave room for the 32 pt target.",
            )
            .of([each(variants([PreviewState::Rest, PreviewState::Pressed])).down([Combination::PHONE]).draws(preview)]),
        ]),
        section("While you act").id("states").of([stack().of([
            explained(
                "Pointer and keyboard",
                "A press changes the fill. Keyboard focus replaces the fine edge. Separate copper from red with a dark inner line. A selected tool keeps its wash after the pointer leaves.",
            )
            .of([each(variants([
                ButtonState::Rest,
                ButtonState::Hover,
                ButtonState::Pressed,
                ButtonState::Focus,
                ButtonState::Selected,
                ButtonState::Disabled,
                ButtonState::Waiting,
            ]))
            .down(ButtonKind::ALL)
            .again([Combination::COMPUTER])
            .draws(desk)]),
            explained(
                "Touch",
                "Show the press immediately. Release restores the resting fill unless the action stays selected. An unavailable action steps back. A waiting action shows progress.",
            )
            .of([
                each(variants([ButtonState::Rest, ButtonState::Pressed, ButtonState::Selected, ButtonState::Disabled, ButtonState::Waiting]))
                    .down(ButtonKind::ALL)
                    .again([Combination::PHONE])
                    .draws(phone),
            ]),
            explained(
                "A pull request carries its state",
                "Keep the familiar colour of the work with dark lettering. An action before a pull request exists uses the ordinary copper fill.",
            )
            .of([each([Work::Draft, Work::Open, Work::Queued, Work::Merged, Work::Closed]).draws(work)]),
        ])]),
    ])
}
