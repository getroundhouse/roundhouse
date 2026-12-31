use gpui_kit::base::Progress;
use gpui_kit::base::motion::{Transition, transition};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Bounds, IntoElement, ParentElement as _, Pixels, RenderOnce, Styled as _, Window, canvas, div, fill, point,
    px, size,
};
use look::{Space, Strength, Typeset as _};

use crate::sides::Side;

/// Leave room for “100%” from the start so the words never change as the number grows.
pub(super) fn compact(cx: &App) -> bool {
    Side::Left.width(cx) < px(252.0)
}

#[derive(IntoElement)]
pub(super) struct FanDots(pub(super) u8);

impl RenderOnce for FanDots {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let percent = self.0;
        let title = "Downloading update";
        let label = if compact(cx) { "Downloading" } else { title };
        let words = h_flex()
            .w_full()
            .justify_between()
            .gap(Space::XSmall)
            .child(div().min_w_0().truncate().child(label))
            .child(div().flex_none().emphasis().child(format!("{percent}%")));
        let bar = v_flex()
            .w_full()
            .pr(Space::Small)
            .text_color(look::colors(cx).text_muted)
            .child(words)
            .child(Lights(percent));
        // The line leaves 5px above the letters. Lift the group by half that to center the letters and dots together.
        Progress::new("update-download")
            .value(f32::from(percent))
            .accessibility_label(title)
            .w_full()
            .relative()
            .bottom(px(2.5))
            .child(bar)
    }
}

/// A row of lights like the fan's, lit as far as an update has got.
#[derive(IntoElement)]
pub(super) struct Lights(pub(super) u8);

impl RenderOnce for Lights {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let reached = f32::from(self.0) / 100.0;
        let fraction = transition("update-lights", reached, Transition::new(look::motion::PANEL), window, cx);
        canvas(|_, _, _| {}, move |bounds, (), window, cx| dots(bounds, fraction, window, look::colors(cx)))
            .w_full()
            .h(Space::XSmall)
    }
}

/// Keep the dots round as the sidebar grows by fitting more into the row.
fn dots(bounds: Bounds<Pixels>, fraction: f32, window: &mut Window, c: &look::Colors) {
    let side = bounds.size.height;
    let across = ((bounds.size.width - side) / Space::Small.size()).round().max(1.0);
    let pitch = (bounds.size.width - side) / across;
    let mut i = 0.0;
    while i <= across {
        let at = bounds.origin + point((pitch * i).round(), Pixels::ZERO);
        let lit = fraction * (across + 1.0) - i;
        let color = if lit <= 0.0 {
            c.control_edge
        } else {
            let light = Strength::XXStrong.of_fading(c.text, 1.0 - (lit - 1.0).abs());
            c.brand.blend(light)
        };
        window.paint_quad(fill(Bounds::new(at, size(side, side)), color).corner_radii(side / 2.0));
        i += 1.0;
    }
}
