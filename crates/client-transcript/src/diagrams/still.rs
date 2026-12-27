use gpui_kit::component::h_flex;
use gpui_kit::{App, IntoElement, ParentElement as _, RenderOnce, SharedString, Window};
use image_view::{Drawing, Ground, Picture};

use super::{Palette, svg};

/// A diagram for a board, drawn at once rather than on another thread.
#[derive(IntoElement)]
pub struct StillDiagram(&'static str);

pub fn still_diagram(text: &'static str) -> StillDiagram {
    StillDiagram(text)
}

impl RenderOnce for StillDiagram {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let drawing = window.use_keyed_state(SharedString::from(self.0), cx, |_, cx| {
            svg(self.0, &Palette::of(cx)).map(|svg| Drawing::parse(&svg, Ground::Pane, cx.svg_renderer()))
        });
        match drawing.read(cx).clone() {
            Ok(Some(drawing)) => {
                let size = drawing.size();
                h_flex().child(Picture::Drawing(drawing).framed(size, 1.0, cx))
            }
            Ok(None) => h_flex().child(self.0),
            Err(why) => h_flex().child(why.said()),
        }
    }
}
