//! Requests put the actions below the body. A failure offers a retry beside its heading.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::{
    AnyElement, App, Bounds, ContentMask, Div, Hsla, IntoElement, ParentElement as _, RenderOnce, Styled as _,
    TransformationMatrix, Window, canvas, div, point, px,
};
use look::{IconSize, IconSizing as _, Space, Strength, Type, Typeset as _};

pub enum Response {
    Waiting(Div),
    Retry(AnyElement),
}

#[derive(IntoElement)]
pub struct TranscriptCard {
    pub icon: IconName,
    pub title: &'static str,
    pub body: Div,
    pub response: Response,
}

impl TranscriptCard {
    /// The same satin copper mark for requests with their own layout, such as a plan preview.
    pub fn request_icon(name: IconName, window: &Window) -> AnyElement {
        let path = name.path();
        canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let colors = look::colors(cx);
                let scale = window.scale_factor();
                let left = (bounds.left() * scale).round();
                let right = (bounds.right() * scale).round();
                // Clip at device pixel boundaries so adjacent slices of the same SVG never overlap.
                let mut x = left;
                while x < right {
                    let along = (x - left + px(0.5)) / (right - left);
                    let color = satin(colors, along);
                    let slice = Bounds::from_corners(
                        point(x / scale, bounds.top()),
                        point((x + px(1.0)) / scale, bounds.bottom()),
                    );
                    window.with_content_mask(Some(ContentMask { bounds: slice }), |window| {
                        let _ = window.paint_svg(bounds, path.clone(), None, TransformationMatrix::unit(), color, cx);
                    });
                    x += px(1.0);
                }
            },
        )
        .size(IconSize::Large.size(window))
        .flex_none()
        .into_any_element()
    }
}

impl RenderOnce for TranscriptCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let heading = |mark: AnyElement| {
            h_flex()
                .gap(Space::Small)
                .child(mark)
                .child(div().flex_1().min_w_0().typeset(Type::Heading, window).child(self.title))
        };
        let card = look::transcript_card();
        match self.response {
            Response::Waiting(actions) => {
                card.child(heading(Self::request_icon(self.icon, window))).child(self.body).rule().child(actions)
            }
            Response::Retry(button) => {
                let mark = Icon::new(self.icon).sized(IconSize::Large, window).text_color(look::colors(cx).stopped);
                card.child(heading(mark.into_any_element()).child(button)).child(self.body)
            }
        }
    }
}

// A broad highlight just left of centre, with shaded copper on either side.
fn satin(colors: &look::Colors, along: f32) -> Hsla {
    let band = |center: f32, width: f32| (1.0 - ((along - center) / width).abs()).max(0.0);
    let shade = band(0.76, 0.25) + band(0.0, 0.23);
    colors
        .brand
        .blend(Strength::Medium.of_fading(colors.pane, shade))
        .blend(Strength::XStrong.of_fading(colors.main, band(0.42, 0.34)))
}

#[cfg(test)]
mod tests {
    use super::satin;

    #[test]
    fn the_copper_highlight_spans_the_middle_of_the_request_icon() {
        let colors = look::Colors::dark();
        let light = |along| satin(&colors, along).l;
        let copper = colors.brand.l;

        assert!(light(0.05) < copper && light(0.8) < copper);
        assert!(light(0.25) > copper && light(0.6) > copper);
        assert!(light(0.4) > light(0.25) && light(0.4) > light(0.6));
    }
}
