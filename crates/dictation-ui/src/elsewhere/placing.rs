//! Where the strip floats: just under the field it dictates into, or over it where there's no room under it, and
//! near the bottom of the screen where the field's place can't be read or the field fills the screen.

/// A rectangle in points, from the top left, across every display, as the system gives a field's place and each
/// display's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

/// A display, by the system's ID for it, and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Display {
    pub(crate) id: u32,
    pub(crate) bounds: Rect,
}

/// Between the strip and the field, or the bottom of the screen.
const GAP: f32 = 8.;
/// How far above the bottom of the screen the strip floats where it isn't by the field, clear of the Dock.
const ABOVE_THE_BOTTOM: f32 = 96.;

impl Rect {
    fn bottom(self) -> f32 {
        self.y + self.height
    }

    fn right(self) -> f32 {
        self.x + self.width
    }

    fn holds(self, x: f32, y: f32) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }
}

/// Where a strip of `size` floats for a field at `field`, on the display it's on, as a rectangle from that display's
/// top left, or `None` with no display. The first display is the main one, which takes it where the field's isn't
/// known.
pub(crate) fn place(field: Option<Rect>, displays: &[Display], (width, height): (f32, f32)) -> Option<(u32, Rect)> {
    let on = |field: Rect| displays.iter().find(|display| display.bounds.holds(field.x, field.y));
    let (display, field) = match field.and_then(|field| Some((on(field)?, field))) {
        Some((display, field)) => (display, Some(field)),
        None => (displays.first()?, None),
    };
    let screen = display.bounds;
    let fits = |y: f32| y >= screen.y && y + height <= screen.bottom();
    let at_the_bottom = screen.bottom() - ABOVE_THE_BOTTOM - height;
    let (x, y) = match field {
        Some(field) => {
            let y =
                [field.bottom() + GAP, field.y - GAP - height].into_iter().find(|y| fits(*y)).unwrap_or(at_the_bottom);
            (field.x, y)
        }
        None => (screen.x + (screen.width - width) / 2., at_the_bottom),
    };
    let x = x.min(screen.right() - width).max(screen.x);
    Some((display.id, Rect { x: x - screen.x, y: y - screen.y, width, height }))
}

#[cfg(test)]
mod tests {
    use super::{Display, Rect, place};

    const SIZE: (f32, f32) = (400., 60.);

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect { x, y, width, height }
    }

    fn displays() -> [Display; 2] {
        [
            Display { id: 1, bounds: rect(0., 0., 1440., 900.) },
            Display { id: 2, bounds: rect(1440., -200., 1920., 1080.) },
        ]
    }

    #[test]
    fn it_floats_just_under_the_field_on_the_display_its_on() {
        assert_eq!(place(Some(rect(100., 200., 300., 30.)), &displays(), SIZE), Some((1, rect(100., 238., 400., 60.))));
        assert_eq!(
            place(Some(rect(1500., 0., 300., 30.)), &displays(), SIZE),
            Some((2, rect(60., 238., 400., 60.))),
            "from that display's top left"
        );
    }

    #[test]
    fn with_no_room_under_the_field_it_floats_over_it_and_kept_on_the_screen() {
        assert_eq!(
            place(Some(rect(1300., 820., 100., 30.)), &displays(), SIZE),
            Some((1, rect(1040., 752., 400., 60.)))
        );
    }

    #[test]
    fn a_field_that_fills_the_screen_or_whose_place_isnt_known_has_it_near_the_bottom() {
        let bottom = Some((1, rect(520., 744., 400., 60.)));

        assert_eq!(place(Some(rect(0., 0., 1440., 900.)), &displays(), SIZE), Some((1, rect(0., 744., 400., 60.))));
        assert_eq!(place(None, &displays(), SIZE), bottom);
        assert_eq!(place(Some(rect(-5000., 0., 10., 10.)), &displays(), SIZE), bottom, "off every display");
        assert_eq!(place(None, &[], SIZE), None);
    }
}
