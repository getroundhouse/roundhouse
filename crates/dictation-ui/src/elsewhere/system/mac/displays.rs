//! The displays a Mac has, and where each is, from the top left of the main one, the menu bar's, which comes first.

use objc2_core_graphics::{CGDirectDisplayID, CGDisplayBounds, CGError, CGGetActiveDisplayList, CGMainDisplayID};

use crate::elsewhere::placing::{Display, Rect};

/// More than any Mac drives.
const AT_MOST: usize = 32;

/// Each active display, the main one first.
pub(crate) fn displays() -> Vec<Display> {
    let mut ids = [0 as CGDirectDisplayID; AT_MOST];
    let mut count = 0_u32;
    let capacity = u32::try_from(AT_MOST).unwrap_or(u32::MAX);
    // SAFETY: `ids` has room for `capacity` IDs, and `count` for how many it wrote.
    let listed = unsafe { CGGetActiveDisplayList(capacity, ids.as_mut_ptr(), &raw mut count) };
    let count = if listed == CGError::Success { usize::try_from(count).unwrap_or(0).min(AT_MOST) } else { 0 };
    let main = CGMainDisplayID();
    let mut listed: Vec<CGDirectDisplayID> = ids[..count].to_vec();
    listed.sort_by_key(|id| *id != main);
    listed
        .into_iter()
        .map(|id| {
            let bounds = CGDisplayBounds(id);
            let (at, size) = (bounds.origin, bounds.size);
            let bounds =
                Rect { x: points(at.x), y: points(at.y), width: points(size.width), height: points(size.height) };
            Display { id, bounds }
        })
        .collect()
}

/// A length on a screen, in points.
#[expect(clippy::cast_possible_truncation, reason = "a place on a screen is far inside what an f32 holds")]
pub(super) fn points(value: f64) -> f32 {
    value as f32
}
