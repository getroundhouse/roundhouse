use serde::{Deserialize, Serialize};

/// A worker refuses one with no columns or no rows, or with more than [`TerminalSize::MOST`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
}

impl TerminalSize {
    /// A client asks for it when its view has room for more. Few enough cells that a whole picture stays small on a
    /// slow link.
    pub const MOST: Self = Self { cols: 600, rows: 200 };

    pub fn is_allowed(self) -> bool {
        (1..=Self::MOST.cols).contains(&self.cols) && (1..=Self::MOST.rows).contains(&self.rows)
    }
}
