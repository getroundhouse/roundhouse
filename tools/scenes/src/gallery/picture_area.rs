//! A box of the window's picture, in its pixels.

use gpui_kit::test::ElementSnapshot;
use image::RgbaImage;

/// An area in the picture's pixels, without its right and bottom edges.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Area {
    pub(super) left: u32,
    pub(super) top: u32,
    pub(super) right: u32,
    pub(super) bottom: u32,
}

impl Area {
    pub(super) fn of(found: &ElementSnapshot, scale: f32) -> Self {
        let bounds = found.bounds();
        let to = |points: gpui_kit::Pixels| to_pixels(f32::from(points), scale);
        Area { left: to(bounds.left()), top: to(bounds.top()), right: to(bounds.right()), bottom: to(bounds.bottom()) }
    }

    pub(super) fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    pub(super) fn and(self, other: Area) -> Area {
        Area {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub(super) fn grown(self, by: u32) -> Area {
        Area {
            left: self.left.saturating_sub(by),
            top: self.top.saturating_sub(by),
            right: self.right + by,
            bottom: self.bottom + by,
        }
    }

    pub(super) fn holds(self, other: Area) -> bool {
        self.left <= other.left && self.top <= other.top && other.right <= self.right && other.bottom <= self.bottom
    }

    pub(super) fn within(self, other: Area) -> Area {
        let (left, top) = (self.left.max(other.left), self.top.max(other.top));
        Area { left, top, right: self.right.min(other.right).max(left), bottom: self.bottom.min(other.bottom).max(top) }
    }
}

#[expect(clippy::expect_used, reason = "a broken fixture must stop the capture")]
pub(super) fn crop_area(image: &RgbaImage, area: Area) -> RgbaImage {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    let src = image.as_raw();
    let src_stride = image.width() as usize * 4;
    let dst_stride = width as usize * 4;
    let left_bytes = area.left as usize * 4;
    let mut out = vec![0u8; dst_stride * height as usize];
    for row in 0..height as usize {
        let s = (area.top as usize + row) * src_stride + left_bytes;
        let d = row * dst_stride;
        out[d..d + dst_stride].copy_from_slice(&src[s..s + dst_stride]);
    }
    RgbaImage::from_raw(width, height, out).expect("buffer matches cropped dimensions")
}

/// The pane's colour is that of `area`'s top left corner. All of `area` if nothing is drawn there.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
pub(super) fn drawn_in(image: &RgbaImage, area: Area) -> Area {
    if area.is_empty() {
        return area;
    }
    let pane = image.get_pixel(area.left, area.top).0;
    let (raw, stride, left) = (image.as_raw(), image.width() as usize * 4, area.left as usize);
    let width = area.right as usize - left;
    let mut pane_row = vec![0u8; width * 4];
    pane_row.as_chunks_mut::<4>().0.fill(pane);
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (width, 0usize, area.bottom, 0u32);
    for y in area.top..area.bottom {
        let start = y as usize * stride + left * 4;
        let row = &raw[start..start + width * 4];
        if row == pane_row.as_slice() {
            continue;
        }
        (min_y, max_y) = (min_y.min(y), y + 1);
        if min_x > 0
            && row[..min_x * 4] != pane_row[..min_x * 4]
            && let Some(dx) = row[..min_x * 4].as_chunks::<4>().0.iter().position(|px| *px != pane)
        {
            min_x = dx;
        }
        if max_x < width
            && row[max_x * 4..] != pane_row[max_x * 4..]
            && let Some(rev) = row[max_x * 4..].as_chunks::<4>().0.iter().rposition(|px| *px != pane)
        {
            max_x += rev + 1;
        }
    }
    if min_y >= max_y {
        return area;
    }
    let (left, right) = (area.left + u32::try_from(min_x).unwrap(), area.left + u32::try_from(max_x).unwrap());
    Area { left, top: min_y, right, bottom: max_y }
}

#[test]
fn drawn_in_finds_the_tightest_box_of_non_pane_pixels() {
    let (pane, ink) = (image::Rgba([10, 20, 30, 255]), image::Rgba([250, 250, 250, 255]));
    let area = Area { left: 2, top: 3, right: 12, bottom: 9 };
    let mut img = RgbaImage::from_pixel(16, 12, pane);
    assert_eq!(drawn_in(&img, area), area);
    img.put_pixel(5, 4, ink);
    img.put_pixel(9, 7, ink);
    assert_eq!(drawn_in(&img, area), Area { left: 5, top: 4, right: 10, bottom: 8 });
    img.put_pixel(2, 6, ink);
    img.put_pixel(11, 8, ink);
    assert_eq!(drawn_in(&img, area), Area { top: 4, ..area });
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped at zero first, and a place in a window is far smaller than u32's range"
)]
pub fn to_pixels(points: f32, scale: f32) -> u32 {
    (points * scale).round().max(0.0) as u32
}
