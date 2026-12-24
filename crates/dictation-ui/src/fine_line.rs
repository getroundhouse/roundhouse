//! Its own entity receives levels and redraws, leaving the host's text and controls out of the animation. Silence
//! and Reduce Motion leave a still line and request no frames.

use std::f32::consts::PI;
use std::time::Instant;

use gpui_kit::{
    App, BorderStyle, Bounds, Context, Corners, Edges, Element as _, Entity, EntityId, Hsla, IntoElement, PathBuilder,
    Pixels, Styled as _, Task, View, ViewElement, Window, canvas, linear_color_stop, linear_gradient, point, px, quad,
    transparent_black,
};
use look::Strength;
use look::motion::Sliding;

pub(crate) struct FineLine {
    visibility: Sliding,
    energy: Sliding,
    since: Instant,
    levels: Option<Task<()>>,
}

impl FineLine {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            visibility: Sliding::at(0.0),
            energy: Sliding::at(0.0),
            since: cx.background_executor().now(),
            levels: None,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn still(cx: &App) -> Self {
        Self { visibility: Sliding::at(1.0), ..Self::new(cx) }
    }

    pub(crate) fn listen(&mut self, levels: flume::Receiver<dictation::Level>, cx: &mut Context<Self>) {
        self.since = cx.background_executor().now();
        self.visibility.go(1.0, cx);
        self.levels = Some(cx.spawn(async move |this, cx| {
            while let Ok(level) = levels.recv_async().await {
                if this
                    .update(cx, |line, cx| {
                        line.energy.go(level.strength(), cx);
                        if !cx.reduce_motion() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub(crate) fn settle(&mut self, cx: &mut Context<Self>) {
        self.levels = None;
        self.energy.go(0.0, cx);
        cx.notify();
    }

    pub(crate) fn hide(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.visibility.go(0.0, cx);
    }
}

/// The frame supplies its corners. Keep the line’s identity so audio levels redraw just this overlay.
struct Edge {
    line: Entity<FineLine>,
    corner: look::Corner,
}

impl FineLine {
    pub(crate) fn edge(line: &Entity<Self>, corner: look::Corner) -> impl IntoElement + use<> {
        ViewElement::new(Edge { line: line.clone(), corner }).into_any()
    }
}

impl View for Edge {
    fn entity_id(&self) -> Option<EntityId> {
        Some(self.line.entity_id())
    }

    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let line = self.line.read(cx);
        let opacity = line.visibility.draw(window, cx);
        let energy = if cx.reduce_motion() { 0.0 } else { line.energy.draw(window, cx) };
        let time = cx.background_executor().now().saturating_duration_since(line.since).as_secs_f32();
        let (color, corner) = (look::colors(cx).brand, self.corner);
        canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                if opacity > 0.0 {
                    paint(bounds, color, corner, opacity, energy, time, window);
                    if energy > 0.0 {
                        window.request_animation_frame();
                    }
                }
            },
        )
        .size_full()
    }
}

fn paint(
    bounds: Bounds<Pixels>,
    color: Hsla,
    corner: look::Corner,
    opacity: f32,
    energy: f32,
    time: f32,
    window: &mut Window,
) {
    window.paint_quad(quad(
        bounds,
        Corners::all(corner.radius()),
        transparent_black(),
        Edges::all(look::EDGE),
        Strength::Soft.of_fading(color, opacity),
        BorderStyle::default(),
    ));
    let margin = look::Space::Medium.size();
    let width = (bounds.size.width - margin * 2.0).max(px(0.0));
    let y = bounds.bottom() - look::EDGE * 1.8;
    let height = if bounds.size.height < px(140.0) { 2.5 } else { 3.5 };
    // Two joined strokes give the hairline transparent ends, without a glow or a highlighted moving point.
    for half in 0..2_u16 {
        let mut path = PathBuilder::stroke(look::EDGE);
        for step in 0..=50_u16 {
            let u = f32::from(half * 50 + step) / 100.0;
            let envelope = (u * PI).sin().powi(2);
            let ripple = 0.68 + 0.32 * (u * 7.0 - time * 2.2).sin();
            let at = point(bounds.left() + margin + width * u, y - px(height * energy * envelope * ripple));
            if step == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if let Ok(path) = path.build() {
            let ink = Strength::XXStrong.of_fading(color, opacity);
            let clear = Strength::XXStrong.of_fading(color, 0.0);
            let (from, to) = if half == 0 { (clear, ink) } else { (ink, clear) };
            window.paint_path(path, linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)));
        }
    }
}
