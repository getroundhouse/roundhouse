// Settings that change as soon as the user flips them.
use board::prelude::*;
use look::on_boards::{Setting, ToggleValue};

fn toggle(value: Variant<ToggleValue>, state: Variant<Setting>, _: Reach) -> Part {
    across().of([frame("setting", look::on_boards::toggle_sample(value.value(), state.value()))])
}

pub fn toggles() -> Board {
    board("Toggles").status(Status::Ready).of([
        says("A toggle applies a setting immediately. The knob’s position tells you the value even when you can’t change it."),
        section("Off and on").id("setting").of([stack().of([explained(
            "Keep the track neutral",
            "Move the knob to the right and lighten the track when the setting is on. Dim the track when the setting is unavailable. Keep the knob in place.",
        )
        .of([each(variants([ToggleValue::Off, ToggleValue::On]))
            .down(variants([Setting::Available, Setting::Disabled]))
            .again(Reach::ALL)
            .draws(toggle)])])]),
    ])
}
