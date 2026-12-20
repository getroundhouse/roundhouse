use std::ops::Range;
use std::sync::Arc;

use gpui_kit::base::text::editor_host::TableCellAt;
use gpui_kit::{HighlightStyle, Hsla, StyleRefinement};

pub(crate) type LeafStyles = Vec<(Range<usize>, HighlightStyle)>;

#[derive(Clone)]
pub(crate) struct Marked {
    /// Header first.
    pub(crate) rows: Arc<dyn Fn(usize) -> Option<StyleRefinement> + Send + Sync>,
    pub(crate) cells: Arc<dyn Fn(TableCellAt) -> Option<StyleRefinement> + Send + Sync>,
    pub(crate) styles: Arc<[(u64, LeafStyles)]>,
    /// Drawn as what's found is, under it.
    pub(crate) behind: Arc<[(u64, Range<usize>, Hsla)]>,
}
