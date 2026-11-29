//! What changed between two versions of a Markdown text, block by block: each block at the top of either, in order,
//! and whether it's in both, or only in the one before or the one after. A block that changed is one removed, as it
//! was, followed by one added, as it is, since a block is the least a text is drawn in, but for a table, whose two
//! versions are drawn as one, with what changed marked in it, as `tables` says.

use std::sync::Arc;

use similar::{Algorithm, DiffOp, capture_diff_slices};

use super::tables::{TableMarks, compared};
use crate::texts::{TopBlock, top_blocks_and_items};

/// How a block of a text changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// It's in both.
    Kept,
    /// It's only in the text as it was.
    Removed,
    /// It's only in the text as it is.
    Added,
    /// It's a table both have, drawn as one, which changed as it says.
    Table(Arc<TableMarks>),
}

/// The blocks of `was` and `is`, in the order they're read: those both have, as `is` has them, and each run of those
/// only one has where it has them, `was`'s first, with a table each run has drawn as one, as [`replaced`] says. Blocks
/// are the same when they say the same, but for space at their ends.
pub(super) fn changed(was: &str, is: &str) -> Vec<(TopBlock, Change)> {
    let (was, is) = (top_blocks_and_items(was), top_blocks_and_items(is));
    let ops = capture_diff_slices(Algorithm::Myers, &says(&was), &says(&is));
    let taking = |blocks: Vec<TopBlock>| blocks.into_iter().map(Some).collect::<Vec<_>>();
    let (mut was, mut is) = (taking(was), taking(is));
    let mut blocks = Vec::new();
    for op in ops {
        let (old, new) = (op.old_range(), op.new_range());
        match op {
            DiffOp::Equal { .. } => blocks.extend(taken(&mut is, new).map(|block| (block, Change::Kept))),
            DiffOp::Delete { .. } | DiffOp::Insert { .. } | DiffOp::Replace { .. } => {
                let removed = taken(&mut was, old).collect();
                blocks.extend(replaced(removed, taken(&mut is, new).collect()));
            }
        }
    }
    blocks
}

/// The blocks of a run `removed` from a text and the run `added` in its place, in the order they're read, `removed`'s
/// first. Each table of `removed` and the table at the same place among those of `added` are drawn as one, after the
/// blocks before either, if they have a column in common. Past the last such pair, all that's left of `removed` comes
/// before all that's left of `added`.
fn replaced(removed: Vec<TopBlock>, added: Vec<TopBlock>) -> Vec<(TopBlock, Change)> {
    let not_a_table = |block: &TopBlock| block.table.is_none();
    let tables = |blocks: &[TopBlock]| blocks.iter().filter(|block| !not_a_table(block)).count();
    let pairs = tables(&removed).min(tables(&added));
    let (mut removed, mut added) = (removed.into_iter().peekable(), added.into_iter().peekable());
    let mut blocks = Vec::new();
    for _ in 0..pairs {
        blocks.extend(std::iter::from_fn(|| removed.next_if(not_a_table)).map(|block| (block, Change::Removed)));
        blocks.extend(std::iter::from_fn(|| added.next_if(not_a_table)).map(|block| (block, Change::Added)));
        let (Some(was), Some(is)) = (removed.next(), added.next()) else { break };
        match compared(&was, &is) {
            // Written again with other spacing, say.
            Some((_, marks)) if marks.change_nothing() => blocks.push((is, Change::Kept)),
            Some((table, marks)) => blocks.push((table, Change::Table(marks))),
            None => blocks.extend([(was, Change::Removed), (is, Change::Added)]),
        }
    }
    blocks.extend(removed.map(|block| (block, Change::Removed)));
    blocks.extend(added.map(|block| (block, Change::Added)));
    blocks
}

/// What each block says, which blocks are compared by.
fn says(blocks: &[TopBlock]) -> Vec<&str> {
    blocks.iter().map(|block| block.source[..block.shown].trim()).collect()
}

/// The blocks at `range`, taken out of `blocks`.
fn taken(blocks: &mut [Option<TopBlock>], range: std::ops::Range<usize>) -> impl Iterator<Item = TopBlock> + '_ {
    blocks[range].iter_mut().filter_map(Option::take)
}
