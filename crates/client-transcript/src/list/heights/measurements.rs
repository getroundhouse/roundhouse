use std::ops::Range;
use std::sync::Arc;

use gpui_kit::{Pixels, px};

pub(super) const FIRST_GUESS: f64 = 48.0;
pub(super) const LEAST_GUESS: f64 = 4.0;

#[derive(Clone, Debug, Default)]
pub(in super::super) struct Heights {
    rows: usize,
    root: Node,
    // The visible window alone controls which rows to skip during layout.
    // Outside it, earlier measurements remain useful as estimates.
    gaps: Vec<Range<usize>>,
}

/// A segment tree of row heights. Unvisited ranges and whole runs of hidden rows each
/// take one node. Cloning for a scrollbar drag shares all unchanged branches.
#[derive(Clone, Debug, Default)]
enum Node {
    #[default]
    Unknown,
    Measured(Pixels),
    Split(Arc<Branch>),
}

#[derive(Clone, Debug)]
struct Branch {
    left: Node,
    right: Node,
    total: Sum,
}

#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    measured: usize,
    height: f64,
}

impl Sum {
    fn plus(self, other: Self) -> Self {
        Self { measured: self.measured + other.measured, height: self.height + other.height }
    }

    fn tall(self, rows: usize, guess: f64) -> f64 {
        self.height + count(rows - self.measured) * guess
    }
}

impl Node {
    fn sum(&self, rows: usize) -> Sum {
        match self {
            Self::Unknown => Sum::default(),
            Self::Measured(height) => Sum { measured: rows, height: count(rows) * height.to_f64() },
            Self::Split(branch) => branch.total,
        }
    }

    fn prefix(&self, size: usize, rows: usize) -> Sum {
        if rows == size {
            return self.sum(size);
        }
        let Self::Split(branch) = self else { return self.sum(rows) };
        let half = size / 2;
        if rows <= half {
            branch.left.prefix(half, rows)
        } else {
            branch.left.sum(half).plus(branch.right.prefix(half, rows - half))
        }
    }

    fn at(&self, size: usize, row: usize) -> Option<Pixels> {
        let half = size / 2;
        match self {
            Self::Unknown => None,
            Self::Measured(height) => Some(*height),
            Self::Split(branch) if row < half => branch.left.at(half, row),
            Self::Split(branch) => branch.right.at(half, row - half),
        }
    }

    fn set(&mut self, size: usize, rows: Range<usize>, height: Option<Pixels>) {
        if rows.is_empty() {
            return;
        }
        if rows == (0..size) {
            *self = height.map_or(Self::Unknown, Self::Measured);
            return;
        }
        let half = size / 2;
        if !matches!(self, Self::Split(_)) {
            if self.at(size, 0) == height {
                return;
            }
            *self = Self::Split(Arc::new(Branch { left: self.clone(), right: self.clone(), total: self.sum(size) }));
        }
        let Self::Split(branch) = self else { return };
        let branch = Arc::make_mut(branch);
        if rows.start < half {
            branch.left.set(half, rows.start..rows.end.min(half), height);
        }
        if rows.end > half {
            branch.right.set(half, rows.start.saturating_sub(half)..rows.end - half, height);
        }
        branch.total = branch.left.sum(half).plus(branch.right.sum(half));
    }

    fn locate(&self, size: usize, rows: usize, down: f64, guess: f64) -> (usize, Pixels) {
        if size == 1 {
            return (0, Pixels::from(down));
        }
        let (left, right) = if let Self::Split(branch) = self { (&branch.left, &branch.right) } else { (self, self) };
        let half = size / 2;
        let above = left.sum(half).tall(half, guess);
        if rows <= half || above > down {
            return left.locate(half, rows.min(half), down, guess);
        }
        let (row, offset) = right.locate(half, rows - half, down - above, guess);
        (half + row, offset)
    }
}

impl Heights {
    pub(in super::super) fn rows(&self) -> usize {
        self.rows
    }

    fn size(&self) -> usize {
        self.rows.next_power_of_two()
    }

    pub(in super::super) fn set_rows(&mut self, rows: usize) {
        self.gaps.clear();
        let mut size = self.size();
        if rows < self.rows {
            self.root.set(size, rows..self.rows, None);
        }
        self.rows = rows;
        while size < self.size() {
            let total = self.root.sum(size);
            let left = std::mem::take(&mut self.root);
            self.root = Node::Split(Arc::new(Branch { left, right: Node::Unknown, total }));
            size *= 2;
        }
        while size > self.size() {
            if let Node::Split(branch) = &self.root {
                self.root = branch.left.clone();
            }
            size /= 2;
        }
    }

    pub(in super::super) fn hide(&mut self, gaps: impl Iterator<Item = Range<usize>>) {
        for gap in gaps.filter(|rows| !rows.is_empty()) {
            self.root.set(self.size(), gap.clone(), Some(px(0.0)));
            self.gaps.push(gap);
        }
    }

    pub(in super::super) fn gap(&self, row: usize) -> Option<Range<usize>> {
        let i = self.gaps.partition_point(|gap| gap.end <= row);
        self.gaps.get(i).filter(|gap| gap.contains(&row)).cloned()
    }

    /// When scrolling back to unloaded history, step over known zero heights
    /// one subtree at a time. A newly loaded row can always be measured again.
    pub(in super::super) fn empty_estimate(&self, row: usize) -> Option<Range<usize>> {
        let (mut node, mut start, mut size) = (&self.root, 0, self.size());
        loop {
            let sum = node.sum(size);
            if sum.measured == size && sum.height == 0.0 {
                return Some(start..start + size);
            }
            let Node::Split(branch) = node else { return None };
            size /= 2;
            if row < start + size {
                node = &branch.left;
            } else {
                node = &branch.right;
                start += size;
            }
        }
    }

    pub(in super::super) fn visible(&self, rows: Range<usize>) -> impl Iterator<Item = Range<usize>> + '_ {
        let first = self.gaps.partition_point(|gap| gap.end <= rows.start);
        let gaps = self.gaps[first..].iter().take_while(move |gap| gap.start < rows.end);
        let mut next = rows.start;
        gaps.cloned().chain(std::iter::once(rows.end..rows.end)).filter_map(move |gap| {
            let run = next..gap.start;
            next = gap.end;
            (!run.is_empty()).then_some(run)
        })
    }

    pub(in super::super) fn measure(&mut self, row: usize, height: Pixels) {
        debug_assert!(self.gap(row).is_none());
        if row < self.rows && self.measured(row) != Some(height) {
            self.root.set(self.size(), row..row + 1, Some(height));
        }
    }

    pub(in super::super) fn forget(&mut self, row: usize) {
        if row < self.rows {
            self.root.set(self.size(), row..row + 1, None);
        }
    }

    pub(in super::super) fn guess(&self) -> Pixels {
        Pixels::from(self.guess_at())
    }

    fn guess_at(&self) -> f64 {
        let all = self.root.sum(self.size());
        if all.measured == 0 { FIRST_GUESS } else { (all.height / count(all.measured)).max(LEAST_GUESS) }
    }

    pub(in super::super) fn measured(&self, row: usize) -> Option<Pixels> {
        (row < self.rows).then(|| self.root.at(self.size(), row)).flatten()
    }

    pub(in super::super) fn height_of(&self, row: usize) -> Pixels {
        self.measured(row).unwrap_or_else(|| self.guess())
    }

    pub(in super::super) fn above(&self, row: usize) -> Pixels {
        let row = row.min(self.rows);
        Pixels::from(self.root.prefix(self.size(), row).tall(row, self.guess_at()))
    }

    pub(in super::super) fn total(&self) -> Pixels {
        self.above(self.rows)
    }

    pub(in super::super) fn row_at(&self, down: Pixels) -> (usize, Pixels) {
        self.root.locate(self.size(), self.rows, down.max(px(0.0)).to_f64(), self.guess_at())
    }
}

#[expect(clippy::cast_precision_loss, reason = "a count of rows, which is exact in an f64 far past any transcript")]
pub(super) fn count(rows: usize) -> f64 {
    rows as f64
}
