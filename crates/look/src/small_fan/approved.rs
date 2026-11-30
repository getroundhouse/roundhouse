//! The small fan as `design/Components/Mark` draws it, which the owner marked ready: at each size it's drawn at
//! there, in the display's pixels, and how the agent's light falls on a mark held still. A layout or a light that
//! differs from these draws a mark the design doesn't show.

use super::layout::Turntable;

/// The fan in a mark's box, with its corner at the window's.
pub(super) struct Approved {
    /// How wide the mark is, in points, and the display's pixels to a point.
    pub(super) width: f32,
    pub(super) scale: f32,
    /// The box, in pixels.
    pub(super) wide: i16,
    pub(super) tall: i16,
    pub(super) dot: i16,
    pub(super) turntable: Turntable,
    /// The fan's middle, from the box's corner.
    pub(super) middle: (f32, f32),
    /// Each row's dots, from the middle, the inner row first.
    pub(super) rows: &'static [&'static [(i16, i16)]],
}

/// The sidebar's mark and the one beside text, on a display with two pixels to a point and with one.
pub(super) const APPROVED: [Approved; 4] = [
    Approved {
        width: 26.,
        scale: 2.,
        wide: 52,
        tall: 32,
        dot: 5,
        turntable: Turntable::Ring { ring: 11, line: 2, pivot: 3 },
        middle: (25.5, 26.5),
        rows: &[
            &[(-14, 0), (-12, -7), (-7, -12), (0, -14), (7, -12), (12, -7), (14, 0)],
            &[
                (-23, 0),
                (-22, -7),
                (-19, -14),
                (-14, -19),
                (-7, -22),
                (0, -23),
                (7, -22),
                (14, -19),
                (19, -14),
                (22, -7),
                (23, 0),
            ],
        ],
    },
    Approved {
        width: 16.,
        scale: 2.,
        wide: 32,
        tall: 20,
        dot: 3,
        turntable: Turntable::Ring { ring: 7, line: 1, pivot: 3 },
        middle: (15.5, 16.5),
        rows: &[
            &[(-8, 0), (-7, -4), (-4, -7), (0, -8), (4, -7), (7, -4), (8, 0)],
            &[
                (-14, 0),
                (-13, -4),
                (-11, -8),
                (-8, -11),
                (-4, -13),
                (0, -14),
                (4, -13),
                (8, -11),
                (11, -8),
                (13, -4),
                (14, 0),
            ],
        ],
    },
    Approved {
        width: 26.,
        scale: 1.,
        wide: 26,
        tall: 16,
        dot: 2,
        turntable: Turntable::Ring { ring: 6, line: 1, pivot: 2 },
        middle: (13., 13.),
        rows: &[
            &[(-7, 0), (-6, -3), (-3, -6), (0, -7), (3, -6), (6, -3), (7, 0)],
            &[
                (-12, 0),
                (-11, -4),
                (-10, -7),
                (-7, -10),
                (-4, -11),
                (0, -12),
                (4, -11),
                (7, -10),
                (10, -7),
                (11, -4),
                (12, 0),
            ],
        ],
    },
    Approved {
        width: 16.,
        scale: 1.,
        wide: 16,
        tall: 10,
        dot: 2,
        turntable: Turntable::Solid(4),
        middle: (8., 8.),
        rows: &[&[(-7, 0), (-6, -3), (-3, -6), (0, -7), (3, -6), (6, -3), (7, 0)]],
    },
];

/// How a mark held still is lit, row by row from the inner one, each dot from the left.
pub(crate) struct Still {
    /// How wide the mark is, in points, and the display's pixels to a point.
    pub(crate) width: f32,
    pub(crate) scale: f32,
    /// How strongly the agent's light shows on each dot while it works.
    pub(crate) working: &'static [&'static [f32]],
    /// The same, with something still running in the background.
    pub(crate) background: &'static [&'static [f32]],
    /// How many of each row's dots have filled in, while the workspace is set up.
    pub(crate) set_up: &'static [usize],
}

/// A mark of two rows, as the sidebar's is.
pub(crate) const TWO_ROWS: Still = Still {
    width: 26.,
    scale: 2.,
    working: &[
        &[0., 0.4504, 0.8529, 0.3162, 0., 0., 0.],
        &[0.4933, 0.8154, 0.7026, 0.3806, 0.0586, 0., 0., 0., 0., 0., 0.],
    ],
    background: &[&[0.5175, 0.7858, 0.2492, 0., 0., 0., 0.], &[0.; 11]],
    set_up: &[2, 2],
};

/// A mark of one row, as the one beside text is on a display with one pixel to a point.
pub(crate) const ONE_ROW: Still = Still {
    width: 16.,
    scale: 1.,
    working: &[&[0., 0.4504, 0.8529, 0.3162, 0., 0., 0.]],
    background: &[&[0.5175, 0.7858, 0.2492, 0., 0., 0., 0.]],
    set_up: &[2],
};
