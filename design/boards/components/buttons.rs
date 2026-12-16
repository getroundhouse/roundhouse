// Buttons keep their shape through a press. The fill and ink depend on the action.
use board::prelude::*;
use look::on_boards::ButtonState;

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
        frame("create", look::on_boards::main_action(look::button("create", ButtonKind::Main, size, "Create").icon(Lucide::Plus))),
        frame(
            "send",
            look::on_boards::main_action(look::icon_button("send", ButtonKind::Main, size, Lucide::ArrowUp).accessibility_label("Send")),
        ),
        frame("stop", look::on_boards::stop(size)),
    ])
}

fn work(value: Work) -> Part {
    across().of([frame("status", look::button("status", ButtonKind::Main, ControlSize::Regular, "View PR").of_work(value))])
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
                "With or without words",
                "An icon beside a label shares its colour. Send and Stop use the same square so the composer stays still when work starts.",
            )
            .of([each(ControlSize::ALL).down(Reach::ALL).draws(shapes)]),
        ])]),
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
