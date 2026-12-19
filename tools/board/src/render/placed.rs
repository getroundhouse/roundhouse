use gpui_kit::{Bounds, Pixels};

use super::drawing::whole_pixels;
use super::laid::Laid;
use crate::id::Id;
use crate::model::{Address, Board, elements};

/// An element with an ID, where a picture shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    pub id: Id,
    pub address: Address,
    pub pixels: PixelBox,
}

/// A box in a picture, in its pixels from its top left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PixelBox {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl PixelBox {
    /// The part of `bounds` that a picture of `region` shows. Each edge is taken to a whole pixel, not each size, so
    /// no box ends past the picture's last pixel.
    pub(super) fn shown(bounds: Bounds<Pixels>, region: Bounds<Pixels>) -> Self {
        let inside = bounds.intersect(&region);
        let across = |edge: Pixels| whole_pixels(f32::from(edge - region.left()));
        let down = |edge: Pixels| whole_pixels(f32::from(edge - region.top()));
        let (left, top) = (across(inside.left()), down(inside.top()));
        let (width, height) = (across(inside.right()).saturating_sub(left), down(inside.bottom()).saturating_sub(top));
        PixelBox { left, top, width, height }
    }

    pub(super) fn right(self) -> u32 {
        self.left + self.width
    }

    pub(super) fn bottom(self) -> u32 {
        self.top + self.height
    }
}

/// Each element with an ID that's laid out inside `region`, an element before what it holds, with the part of its box
/// that a picture of `region` shows.
pub(super) fn placed(board: &Board, laid: &Laid, region: Bounds<Pixels>) -> Vec<Placed> {
    elements(board)
        .into_iter()
        .filter_map(|walked| {
            let pixels = PixelBox::shown(laid.bounds(&walked.address)?, region);
            if pixels.width == 0 || pixels.height == 0 {
                return None;
            }
            Some(Placed { id: walked.element.id()?.clone(), address: walked.address, pixels })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px, size};

    use super::*;

    #[test]
    fn a_box_on_part_of_a_point_ends_no_later_than_the_picture_does() {
        let region = Bounds::new(point(px(100.0), px(40.0)), size(px(10.0), px(10.0)));
        let to_the_edge = Bounds::new(point(px(100.25), px(40.0)), size(px(9.75), px(10.0)));
        let past_it = Bounds::new(point(px(96.0), px(44.5)), size(px(40.0), px(2.0)));
        let beside_it = Bounds::new(point(px(120.0), px(40.0)), size(px(4.0), px(4.0)));

        let shown = |bounds| PixelBox::shown(bounds, region);

        // A quarter of a point is taken up to a pixel, so its width is a pixel less and it ends at the 20th.
        assert_eq!(shown(to_the_edge), PixelBox { left: 1, top: 0, width: 19, height: 20 });
        assert_eq!(shown(past_it), PixelBox { left: 0, top: 9, width: 20, height: 4 });
        assert_eq!(shown(beside_it).width, 0);
    }
}
