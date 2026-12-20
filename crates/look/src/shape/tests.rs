use gpui_kit::{AbsoluteLength, Styled as _, div};

use super::{Corner, Shaped as _};

#[test]
fn each_corner_rounds_all_four_as_far_as_it_says() {
    for &corner in Corner::ALL {
        let mut rounded = div().corners(corner);
        let radii = &rounded.style().corner_radii;

        let radius = Some(AbsoluteLength::from(corner.radius()));
        let all = [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left];
        assert_eq!(all, [radius; 4], "{corner:?}");
    }
}

#[test]
fn a_corner_on_top_rounds_only_the_top_two() {
    for &corner in Corner::ALL {
        let mut rounded = div().corners_top(corner);
        let radii = &rounded.style().corner_radii;

        let radius = Some(AbsoluteLength::from(corner.radius()));
        let all = [radii.top_left, radii.top_right, radii.bottom_right, radii.bottom_left];
        assert_eq!(all, [radius, radius, None, None], "{corner:?}");
    }
}
