//! A block that changed is one removed followed by one added, since a block is the least a text is drawn in, but for a
//! table, whose two versions are drawn as one, as `tables` says.

use std::sync::Arc;

use similar::{Algorithm, DiffOp, capture_diff_slices};

use super::tables::{TableMarks, compared};
use crate::texts::{TopBlock, top_blocks_and_items};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Kept,
    Removed,
    Added,
    Table(Arc<TableMarks>),
}

/// In the order they're read: the blocks both have, as `is` has them, and each run of those only one has where it has
/// them, `was`'s first. Blocks are the same when they say the same, but for space at their ends.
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

/// Each table of `removed` and the table at the same place among those of `added` are drawn as one, if they have a
/// column in common. Past the last such pair, all that's left of `removed` comes before all that's left of `added`.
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

fn says(blocks: &[TopBlock]) -> Vec<&str> {
    blocks.iter().map(|block| block.source[..block.shown].trim()).collect()
}

fn taken(blocks: &mut [Option<TopBlock>], range: std::ops::Range<usize>) -> impl Iterator<Item = TopBlock> + '_ {
    blocks[range].iter_mut().filter_map(Option::take)
}
