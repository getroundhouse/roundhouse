use std::collections::HashMap;

use gpui_kit::{Pixels, Point};

/// What drawing the rows between lines keeps from one frame to the next.
#[derive(Debug, Default)]
pub(crate) struct Layer {
    /// How tall each row drawn at its content's height is, and the width it was measured at. A row is measured again
    /// only at another width, or when the host says what's in it changed, so a frame that changes nothing measures
    /// nothing.
    pub(crate) measured: HashMap<u64, (Pixels, Pixels)>,
    /// The side and the line the pointer is over.
    pub(crate) hovered: Option<(usize, usize)>,
    /// Where each side was scrolled to, down and sideways, as it was last drawn. `None` for a side not drawn yet.
    pub(super) scrolled: Vec<Option<(Point<Pixels>, f64)>>,
    /// The side that leads in the next frame, as one scrolled to show a match.
    pub(crate) lead: Option<usize>,
    /// How wide each side was as it was last drawn, and which rows its lines were in then, by the version the editor
    /// gives them. `None` for a side not drawn yet.
    pub(super) drawn: Vec<Option<(Pixels, usize)>>,
}

impl Layer {
    /// As many sides as `count`, the first still where it was, and any after it new.
    pub(crate) fn reshaped(&mut self, count: usize) {
        self.scrolled.truncate(1);
        self.scrolled.resize(count, None);
        self.drawn.truncate(1);
        self.drawn.resize(count, None);
        self.hovered = None;
    }
}
