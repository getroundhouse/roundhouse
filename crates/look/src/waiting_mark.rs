use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::{App, Bounds, IntoElement, RenderOnce, Window, canvas, size};

use crate::colors::colors;
use crate::fan::{self, Fan};
use crate::icon_sizes::IconSize;
use crate::mark::sized;
use crate::task_ring::{TaskRing, paint_task_ring};

/// How far along the fan the light fades out where it ends, so a dot comes on gradually.
const EDGE: f32 = 0.04;

/// A large mark for a screen that's waiting. The task ring takes the place of the turntable, and turns whether or not
/// the wait gets anywhere. Every dot is lit.
#[derive(IntoElement)]
pub struct WaitingMark {
    reached: f32,
}

pub fn waiting_mark() -> WaitingMark {
    WaitingMark { reached: 1.0 }
}

impl WaitingMark {
    /// Lights the fan from left to right as far as the wait has got, where that's known.
    #[must_use]
    pub fn reached(self, percent: Option<u8>) -> Self {
        Self { reached: percent.map_or(1.0, |percent| f32::from(percent.min(100)) / 100.0) }
    }
}

impl RenderOnce for WaitingMark {
    #[expect(
        clippy::disallowed_methods,
        reason = "the mark's own drawing, whose dots come on as the light reaches them"
    )]
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let width = IconSize::Large.size(window) * 8.0;
        let reached = transition("waiting-mark", self.reached, Transition::new(crate::motion::PANEL), window, cx);
        let (lit, unlit) = (colors(cx).brand, colors(cx).control_edge);
        let mark = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let fan = Fan::within(bounds);
                fan::in_one_layer(window, |window| {
                    for dot in fan.dots() {
                        fan::disc(window, dot.at, fan.dot, unlit.blend(lit.alpha(light(dot.along, reached))));
                    }
                });
                // The ring covers seven tenths of its box, so a fifth of the width gives it the turntable's diameter.
                let side = bounds.size.width / 5.0;
                let ring = Bounds::centered_at(fan.center, size(side, side));
                if paint_task_ring(TaskRing::Running, ring, window, cx) {
                    window.request_animation_frame();
                }
            },
        );
        sized(mark, width)
    }
}

/// How lit a dot `along` the fan is, from 0 to 1. The edge starts before the first dot and ends past the last.
fn light(along: f32, reached: f32) -> f32 {
    ((reached - along) / EDGE + reached).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::light;

    #[test]
    fn the_light_goes_from_no_dots_to_every_dot() {
        let lit = |reached| Vec::from_fn(11, |tenth| light(crate::fan::as_f32(tenth) / 10.0, reached));

        let (none, half, all) = (lit(0.0), lit(0.5), lit(1.0));

        assert!(none.iter().all(|light| *light <= 0.0), "{none:?}");
        assert!(half[..5].iter().all(|light| *light >= 1.0) && half[6..].iter().all(|light| *light <= 0.0), "{half:?}");
        assert!(all.iter().all(|light| *light >= 1.0), "{all:?}");
    }
}
