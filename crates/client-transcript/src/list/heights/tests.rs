use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;

fn heights(rows: &[Option<f32>]) -> Heights {
    let mut heights = Heights::default();
    heights.set_rows(rows.len());
    for (row, height) in rows.iter().enumerate() {
        if let Some(height) = height {
            heights.measure(row, px(*height));
        }
    }
    heights
}

/// The law below pins where a row starts and a place inside one. This pins what it leaves open, at a row of no height
/// and past the end.
#[test]
fn a_place_down_the_transcript_is_in_the_row_that_covers_it() {
    let all = heights(&[Some(10.0), None, Some(30.0), None, Some(0.0), Some(50.0)]);

    assert_eq!(all.row_at(px(0.0)), (0, px(0.0)));
    assert_eq!(all.row_at(px(9.0)), (0, px(9.0)));
    assert_eq!(all.row_at(px(10.0)), (1, px(0.0)));
    assert_eq!(all.row_at(px(40.0)), (2, px(7.5)));
    assert_eq!(all.row_at(px(85.0)), (5, px(0.0)), "a row of no height covers nothing");
    assert_eq!(all.row_at(px(134.0)), (5, px(49.0)));
    assert_eq!(all.row_at(px(500.0)), (5, px(415.0)), "past the end, it's the last row");
}

#[derive(Clone, Debug)]
enum Change {
    /// Sets how many rows there are, as when the agent adds some or a prompt that was sent is taken back.
    Rows(usize),
    /// The row is taken modulo how many there are.
    Measured(usize, u16),
    /// Taken the same way.
    Forgotten(usize),
}

fn change() -> impl Strategy<Value = Change> {
    prop_oneof![
        (0usize..70).prop_map(Change::Rows),
        // Quarters of a pixel, and often none, as many rows show nothing.
        (0usize..70, prop_oneof![Just(0u16), 0u16..2000]).prop_map(|(row, quarters)| Change::Measured(row, quarters)),
        (0usize..70).prop_map(Change::Forgotten),
    ]
}

fn after(changes: &[Change]) -> (Heights, Vec<Option<f32>>) {
    let (mut heights, mut plain) = (Heights::default(), Vec::new());
    for change in changes {
        match change {
            Change::Rows(rows) => {
                heights.set_rows(*rows);
                plain.resize(*rows, None);
            }
            Change::Measured(row, quarters) if !plain.is_empty() => {
                let (row, height) = (row % plain.len(), f32::from(*quarters) / 4.0);
                heights.measure(row, px(height));
                plain[row] = Some(height);
            }
            Change::Forgotten(row) if !plain.is_empty() => {
                let row = row % plain.len();
                heights.forget(row);
                plain[row] = None;
            }
            Change::Measured(..) | Change::Forgotten(_) => {}
        }
    }
    (heights, plain)
}

fn counted(plain: &[Option<f32>]) -> Vec<f64> {
    let measured: Vec<f64> = plain.iter().flatten().map(|height| f64::from(*height)).collect();
    let guess = if measured.is_empty() {
        FIRST_GUESS
    } else {
        (measured.iter().sum::<f64>() / count(measured.len())).max(LEAST_GUESS)
    };
    plain.iter().map(|height| height.map_or(guess, f64::from)).collect()
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn a_row_starts_where_the_rows_before_it_add_up_to(changes in vec(change(), 0..200)) {
        let (heights, plain) = after(&changes);
        let counted = counted(&plain);

        prop_assert_eq!(heights.rows(), plain.len());
        let mut above = 0.;
        for (row, height) in counted.iter().enumerate() {
            prop_assert!((heights.above(row).to_f64() - above).abs() < 0.01, "row {} starts at {}", row, above);
            prop_assert!((heights.height_of(row).to_f64() - height).abs() < 0.01, "row {} is {} tall", row, height);
            above += height;
        }
        prop_assert!((heights.total().to_f64() - above).abs() < 0.01);
    }

    #[test]
    fn hidden_ranges_keep_their_heights_as_estimates_when_the_window_moves(
        changes in vec(change(), 0..120),
        hidden in vec(any::<bool>(), 70),
        down in 0f32..1.2,
    ) {
        let (mut heights, mut plain) = after(&changes);
        let original = heights.clone();
        let original_total = heights.total();
        let gaps = hidden[..plain.len()].chunk_by(|a, b| a == b).scan(0, |start, run| {
            let rows = *start..*start + run.len();
            *start = rows.end;
            Some(run[0].then_some(rows))
        }).flatten();
        heights.hide(gaps);
        for (row, hide) in plain.iter_mut().zip(hidden) {
            if hide {
                *row = Some(0.0);
            }
        }

        let expected = self::heights(&plain);
        prop_assert_eq!(heights.total(), expected.total());
        let at = expected.total() * down;
        prop_assert_eq!(heights.row_at(at), expected.row_at(at));
        for row in 0..plain.len() {
            prop_assert_eq!(heights.above(row), expected.above(row));
        }
        heights.set_rows(plain.len());
        prop_assert_eq!(heights.total(), expected.total());
        prop_assert_eq!(original.total(), original_total);
        for row in 0..plain.len() {
            prop_assert!(heights.gap(row).is_none());
            heights.measure(row, px(12.0));
        }
        prop_assert_eq!(heights.total(), px(12.0) * plain.len());
    }

    #[test]
    fn a_place_is_in_the_row_it_is_found_in(changes in vec(change(), 1..200), down in 0f32..1.2) {
        let (heights, plain) = after(&changes);
        prop_assume!(!plain.is_empty());
        let down = heights.total() * down;

        let (row, offset) = heights.row_at(down);

        prop_assert!(row < plain.len());
        prop_assert!(offset >= px(0.));
        prop_assert!((heights.above(row) + offset - down).abs() < px(0.01), "row {} and {:?} into it", row, offset);
        // Unless it's past the end, which is in the last row.
        if down < heights.total() - px(0.01) {
            prop_assert!(offset < heights.height_of(row) + px(0.01), "{:?} into row {}, which is {:?}", offset, row, heights.height_of(row));
        }
    }
}
