//! What a text is drawn marked with besides what's selected and found, such as what changed in a table that a
//! document's diff shows: a style for each of its tables' rows and cells, and for ranges of its leaves, and a colour
//! behind ranges of its leaves.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::text::editor_host::TableCellAt;
use gpui_kit::{HighlightStyle, Hsla, StyleRefinement};

/// Styles of ranges of a leaf's text.
pub(crate) type LeafStyles = Vec<(Range<usize>, HighlightStyle)>;

/// What a text is drawn marked with.
#[derive(Clone)]
pub(crate) struct Marked {
    /// The style of each row of its tables, header first, over the style the kit gives a row.
    pub(crate) rows: Arc<dyn Fn(usize) -> Option<StyleRefinement> + Send + Sync>,
    /// The style of each cell of its tables, over the style the kit gives a cell.
    pub(crate) cells: Arc<dyn Fn(TableCellAt) -> Option<StyleRefinement> + Send + Sync>,
    /// The style of ranges of its leaves, by key, over the style the kit gives their text.
    pub(crate) styles: Arc<[(u64, LeafStyles)]>,
    /// What's drawn behind ranges of its leaves, by key, as what's found is, under it.
    pub(crate) behind: Arc<[(u64, Range<usize>, Hsla)]>,
}
