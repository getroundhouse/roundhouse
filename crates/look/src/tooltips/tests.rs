use super::style::{CORNER, WIDEST};
use crate::colors::Colors;
use crate::dimensions::Reach;
use crate::shape::Corner;
use crate::typography::{Type, rem};

#[test]
fn a_tooltip_is_drawn_as_what_opens_over_the_rest_but_with_a_controls_corners() {
    let style = super::style(&Colors::dark(), Reach::Desk).style.unwrap();
    assert_eq!(style.max_size.width, Some(WIDEST.into()));
    assert_eq!(CORNER, Corner::Control);
    assert_eq!(style.box_shadow, Some(crate::raised::shadow(&Colors::dark())));
}

/// The kit holds a tooltip's style once for the whole app, with no window to ask.
#[test]
fn a_tooltips_text_is_sized_for_the_reach_the_app_gives() {
    for reach in Reach::ALL {
        let style = super::style(&Colors::dark(), reach).style.unwrap();

        let size = style.text.font_size.map(|size| size.to_pixels(rem(reach)));
        assert_eq!(size, Some(Type::Detail.size_at(reach, rem(reach))), "{reach:?}");
    }
}
