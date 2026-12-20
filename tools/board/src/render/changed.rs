//! What changed between the picture a drawing writes over and the one it writes, from the two pictures alone, so
//! nothing is kept between one drawing and the next.

use image::{RgbaImage, imageops};

use super::drawing::Rendered;
use super::placed::{PixelBox, Placed};
use crate::id::Id;

/// How a board's picture differs from the one before it.
#[derive(Debug, PartialEq, Eq)]
pub struct Changed {
    /// The elements whose pixels changed, by ID, in the order they're written. One that mostly changed stands for what
    /// it holds. Of any other, what it holds that changed is named, and it is too only where it changed outside those.
    /// Where that's more than a dozen, as when most of the board moved, only the outermost are named.
    pub ids: Vec<Id>,
    /// Whether pixels changed that no element with an ID holds.
    pub elsewhere: bool,
    /// The part of the new picture that holds every pixel that changed, or `None` where only its size did.
    pub region: Option<RgbaImage>,
    /// The picture's size before, in pixels, where it isn't the new one's.
    pub was: Option<(u32, u32)>,
}

/// The most elements named one by one. Past it, an agent learns more from the few that hold them.
pub(super) const MANY: usize = 12;
/// Kept round the pixels that changed, in pixels, so what changed is seen in what's next to it.
const AROUND: u32 = 32;

/// How `after` differs from `before`, the picture it's written over, or `None` where it's the same picture.
pub fn changed(before: &RgbaImage, after: &Rendered) -> Option<Changed> {
    let was = (before.dimensions() != after.image.dimensions()).then(|| before.dimensions());
    if was.is_none() && before.as_raw() == after.image.as_raw() {
        return None;
    }
    let differs = Differs::between(before, &after.image);
    let Some(bounds) = differs.bounds() else {
        return was.map(|was| Changed { ids: Vec::new(), elsewhere: false, region: None, was: Some(was) });
    };
    let placed = &after.placed;
    let under = |outer: &Placed, each: &Placed| outer != each && outer.address.holds(&each.address);
    let outermost = |each: &&Placed| !placed.iter().any(|outer| under(outer, each));
    let mut ids = Vec::new();
    let mut stood_for: Vec<&Placed> = Vec::new();
    for each in placed {
        let count = differs.count(each.pixels);
        if count == 0 || stood_for.iter().any(|outer| under(outer, each)) {
            continue;
        }
        if count * 2 > u64::from(each.pixels.width) * u64::from(each.pixels.height) {
            stood_for.push(each);
            ids.push(each.id.clone());
            continue;
        }
        let held = placed.iter().filter(|held| under(each, held));
        let nearest = held.filter(|held| !placed.iter().any(|between| under(each, between) && under(between, held)));
        if count > nearest.map(|held| differs.count(held.pixels)).sum() {
            ids.push(each.id.clone());
        }
    }
    let outer: Vec<(&Placed, u64)> =
        placed.iter().filter(outermost).map(|each| (each, differs.count(each.pixels))).collect();
    if ids.len() > MANY {
        ids = outer.iter().filter(|(_, count)| *count > 0).map(|(each, _)| each.id.clone()).collect();
    }
    let named: u64 = outer.iter().map(|(_, count)| count).sum();
    let (width, height) = after.image.dimensions();
    let (left, top) = (bounds.left.saturating_sub(AROUND), bounds.top.saturating_sub(AROUND));
    let (right, bottom) = ((bounds.right() + AROUND).min(width), (bounds.bottom() + AROUND).min(height));
    let region = imageops::crop_imm(&after.image, left, top, right - left, bottom - top).to_image();
    Some(Changed { ids, elsewhere: differs.count(bounds) > named, region: Some(region), was })
}

/// Which of a picture's pixels aren't the same pixel of the one before, or are past its edge.
struct Differs {
    width: u32,
    pixels: Vec<bool>,
}

impl Differs {
    fn between(before: &RgbaImage, after: &RgbaImage) -> Self {
        let (width, height) = after.dimensions();
        let (before_w, before_h) = before.dimensions();
        let shared_w = width.min(before_w) as usize;
        let shared_h = height.min(before_h) as usize;
        let w = width as usize;
        let bw = before_w as usize;
        let before_raw = before.as_raw();
        let after_raw = after.as_raw();
        let mut pixels = vec![false; w * height as usize];
        for y in 0..height as usize {
            let row = &mut pixels[y * w..(y + 1) * w];
            if y >= shared_h {
                row.fill(true);
                continue;
            }
            let a_row = &after_raw[y * w * 4..(y * w + shared_w) * 4];
            let b_row = &before_raw[y * bw * 4..(y * bw + shared_w) * 4];
            if a_row != b_row {
                let (a_px, b_px) = (a_row.as_chunks::<4>().0, b_row.as_chunks::<4>().0);
                for (diff, (a, b)) in row[..shared_w].iter_mut().zip(a_px.iter().zip(b_px)) {
                    *diff = a != b;
                }
            }
            row[shared_w..].fill(true);
        }
        Differs { width, pixels }
    }

    fn row(&self, y: u32, from: u32, to: u32) -> &[bool] {
        let start = y as usize * self.width as usize;
        &self.pixels[start + from as usize..start + to as usize]
    }

    /// How many pixels in `within` differ.
    fn count(&self, within: PixelBox) -> u64 {
        let rows = within.top..within.bottom();
        rows.map(|y| self.row(y, within.left, within.right()).iter().filter(|differs| **differs).count() as u64).sum()
    }

    /// The smallest box that holds every pixel that differs.
    fn bounds(&self) -> Option<PixelBox> {
        let height = u32::try_from(self.pixels.len() / (self.width.max(1) as usize)).unwrap_or(u32::MAX);
        let differing = |y: &u32| self.row(*y, 0, self.width).contains(&true);
        let (top, bottom) = ((0..height).find(differing)?, (0..height).rfind(differing)?);
        let across = |x: &u32| (top..=bottom).any(|y| self.row(y, *x, *x + 1)[0]);
        let (left, right) = ((0..self.width).find(across)?, (0..self.width).rfind(across)?);
        Some(PixelBox { left, top, width: right - left + 1, height: bottom - top + 1 })
    }
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;
    use crate::model::{Address, Step};

    const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);

    /// A picture 200 by 100 of a section, `now`, that holds a row, `row`, which holds a small `chip`, and beside the
    /// section a `rail`.
    fn drawn(image: RgbaImage) -> Rendered {
        let placed = |id: &str, steps: &[usize], (left, top, width, height): (u32, u32, u32, u32)| Placed {
            id: Id::new(id).unwrap(),
            address: Address(steps.iter().map(|step| Step::Node(*step)).collect()),
            pixels: PixelBox { left, top, width, height },
        };
        let placed = vec![
            placed("now", &[0], (10, 10, 100, 80)),
            placed("row", &[0, 0], (20, 20, 80, 20)),
            placed("chip", &[0, 0, 0], (20, 20, 10, 10)),
            placed("rail", &[1], (150, 10, 40, 80)),
        ];
        Rendered { image, warnings: Vec::new(), scale: 1.0, placed }
    }

    fn with(pixels: &[(u32, u32, u32, u32)]) -> RgbaImage {
        let mut image = RgbaImage::new(200, 100);
        for &(left, top, width, height) in pixels {
            for (x, y) in (left..left + width).flat_map(|x| (top..top + height).map(move |y| (x, y))) {
                image.put_pixel(x, y, WHITE);
            }
        }
        image
    }

    fn ids(changed: &Changed) -> Vec<&str> {
        changed.ids.iter().map(Id::as_str).collect()
    }

    #[test]
    fn what_changed_is_named_by_the_innermost_element_unless_most_of_one_did() {
        let before = RgbaImage::new(200, 100);

        let same = changed(&before, &drawn(with(&[])));
        let in_the_chip = changed(&before, &drawn(with(&[(22, 22, 2, 2)]))).unwrap();
        let in_the_row_beside_it = changed(&before, &drawn(with(&[(22, 22, 2, 2), (60, 30, 2, 2)]))).unwrap();
        let most_of_the_section = changed(&before, &drawn(with(&[(10, 10, 100, 60)]))).unwrap();
        let in_no_element = changed(&before, &drawn(with(&[(160, 20, 2, 2), (130, 50, 2, 2)]))).unwrap();

        assert_eq!(same, None);
        assert_eq!((ids(&in_the_chip), in_the_chip.elsewhere), (vec!["chip"], false));
        assert_eq!(ids(&in_the_row_beside_it), ["row", "chip"]);
        assert_eq!(ids(&most_of_the_section), ["now"]);
        assert_eq!((ids(&in_no_element), in_no_element.elsewhere), (vec!["rail"], true));
        // The two pixels that changed and 32 more on each side, as far as the picture goes.
        assert_eq!(in_the_chip.region.as_ref().map(RgbaImage::dimensions), Some((56, 56)));
        assert_eq!(in_the_chip.was, None);
    }

    #[test]
    fn where_many_elements_changed_only_the_outermost_are_named() {
        let before = RgbaImage::new(200, 100);
        let chips = u32::try_from(MANY).unwrap() + 1;
        // A column of small chips in the section, a pixel's width of each changed, and a line across the board's top.
        let mut after = drawn(with(&[(0, 0, 200, 2), (20, 48, 1, 3 * chips)]));
        after.placed.extend((0..chips).map(|index| Placed {
            id: Id::new(format!("chip-{index}")).unwrap(),
            address: Address(vec![Step::Node(0), Step::Node(index as usize + 1)]),
            pixels: PixelBox { left: 20, top: 48 + 3 * index, width: 4, height: 3 },
        }));

        let found = changed(&before, &after).unwrap();

        assert_eq!((ids(&found), found.elsewhere), (vec!["now"], true));
    }

    #[test]
    fn a_picture_of_another_size_says_what_it_was_and_counts_what_is_past_the_old_edge() {
        let taller = changed(&RgbaImage::new(200, 60), &drawn(RgbaImage::new(200, 100))).unwrap();
        let wider = changed(&RgbaImage::new(140, 100), &drawn(RgbaImage::new(200, 100))).unwrap();
        let shorter = changed(&RgbaImage::new(200, 120), &drawn(RgbaImage::new(200, 100))).unwrap();

        assert_eq!((taller.was, ids(&taller)), (Some((200, 60)), vec!["now", "rail"]));
        assert_eq!(taller.region.as_ref().map(RgbaImage::dimensions), Some((200, 72)));
        assert_eq!((wider.was, ids(&wider)), (Some((140, 100)), vec!["rail"]));
        assert_eq!(shorter, Changed { ids: Vec::new(), elsewhere: false, region: None, was: Some((200, 120)) });
    }
}
