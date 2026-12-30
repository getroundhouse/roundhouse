use super::*;

const TALL: Pixels = px(300.0);

struct TestRows {
    heights: Vec<f32>,
    gap: Option<std::ops::Range<usize>>,
    known: bool,
    changed: Vec<usize>,
    /// The rows before this one haven't been fetched, and are taken to be 40 tall.
    fetched_from: usize,
    drew: Vec<usize>,
}

impl TestRows {
    fn of(heights: &[f32]) -> Self {
        Self {
            heights: heights.to_vec(),
            gap: None,
            known: false,
            changed: Vec::new(),
            fetched_from: 0,
            drew: Vec::new(),
        }
    }

    fn measured(heights: &[f32]) -> Self {
        Self { known: true, ..Self::of(heights) }
    }

    fn from(mut self, start: Start) -> (Layout<()>, Vec<usize>) {
        let layout = lay_out(self.heights.len(), start, TALL, &mut self);
        self.drew.sort_unstable();
        (layout, self.drew)
    }
}

impl Rows<()> for TestRows {
    fn gap(&self, row: usize) -> Option<std::ops::Range<usize>> {
        self.gap.clone().filter(|gap| gap.contains(&row))
    }

    fn kept(&self, row: usize) -> Option<Pixels> {
        let known = self.known && row >= self.fetched_from && !self.changed.contains(&row);
        known.then(|| px(self.heights[row]))
    }

    fn draw(&mut self, row: usize) -> Option<(Pixels, ())> {
        self.drew.push(row);
        (row >= self.fetched_from).then(|| (px(self.heights[row]), ()))
    }

    fn guess(&self, _: usize) -> Pixels {
        px(40.0)
    }
}

fn top(row: usize, offset: f32) -> Start {
    Start::Top { at: Place { row, offset: px(offset) }, moved: px(0.0) }
}

fn moved(row: usize, moved: f32) -> Start {
    Start::Top { at: Place { row, offset: px(0.0) }, moved: px(moved) }
}

fn anchored(row: usize, top: f32, moved: f32) -> Start {
    Start::Anchored { at: Anchor { row, top: px(top) }, moved: px(moved) }
}

fn at(row: usize, offset: f32) -> Place {
    Place { row, offset: px(offset) }
}

fn tops(layout: &Layout<()>) -> Vec<(usize, Pixels)> {
    layout.rows.iter().map(|row| (row.row, row.top)).collect()
}

fn shown(layout: &Layout<()>) -> Vec<usize> {
    layout.rows.iter().filter(|row| row.drawn.is_some()).map(|row| row.row).collect()
}

#[test]
fn keeping_to_the_latest_row_puts_its_end_at_the_windows_bottom() {
    let (layout, _) = TestRows::of(&[50.0; 100]).from(Start::Latest);

    let last = layout.rows.back().unwrap();
    assert_eq!((last.row, last.bottom()), (99, TALL));
    assert_eq!(layout.top, at(94, 0.0));
    assert!(layout.end_in_sight);
    // Above the window too, for as far as rows are laid out past it.
    assert_eq!(layout.rows.front().unwrap().row, 86);
}

#[test]
fn a_transcript_shorter_than_the_window_sits_at_its_top() {
    for start in [Start::Latest, top(2, 30.0), moved(0, -80.0), anchored(1, 200.0, 0.0)] {
        let (layout, _) = TestRows::of(&[50.0, 60.0, 70.0]).from(start);

        assert_eq!(tops(&layout), [(0, px(0.0)), (1, px(50.0)), (2, px(110.0))], "{start:?}");
        assert_eq!(layout.top, Place::default());
        assert!(layout.end_in_sight);
    }
}

#[test]
fn rows_are_laid_from_the_row_at_the_top_to_a_little_past_the_bottom() {
    let (layout, _) = TestRows::of(&[50.0; 100]).from(top(10, 20.0));

    assert_eq!(layout.top, at(10, 20.0));
    assert!(tops(&layout).contains(&(10, px(-20.0))) && tops(&layout).contains(&(11, px(30.0))));
    let last = layout.rows.back().unwrap();
    assert!(last.bottom() >= TALL + OVERDRAW && last.top < TALL + OVERDRAW, "{:?}", last.row);
    assert!(!layout.end_in_sight);
}

#[test]
fn a_top_the_wheel_moved_is_found_by_the_rows_it_passed() {
    // The wheel brought 120 px of earlier rows into view: all of rows 9 and 8, and 20 px of row 7.
    let (scrolled_back, _) = TestRows::of(&[50.0; 100]).from(moved(10, -120.0));
    let (scrolled_on, _) = TestRows::of(&[50.0; 100]).from(moved(10, 120.0));
    // Rows of other heights are passed at the heights they have.
    let uneven = [50.0, 10.0, 0.0, 200.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0, 50.0];
    let (uneven, _) = TestRows::of(&uneven).from(moved(4, -100.0));

    assert_eq!(scrolled_back.top, at(7, 30.0));
    assert_eq!(scrolled_on.top, at(12, 20.0));
    assert_eq!(uneven.top, at(3, 100.0));
}

#[test]
fn a_place_further_into_its_row_than_the_row_is_now_tall_is_the_rows_end() {
    let mut heights = [50.0; 100];
    heights[10] = 30.0;

    let (layout, _) = TestRows::of(&heights).from(top(10, 1500.0));
    let (and_moved, _) = TestRows::of(&heights).from(Start::Top { at: at(10, 1500.0), moved: px(-10.0) });

    assert_eq!(layout.top, at(11, 0.0), "the rows after it aren't passed by as far as it shrank");
    assert_eq!(and_moved.top, at(10, 20.0), "and what the wheel has moved since is from there");
}

#[test]
fn the_rows_above_the_row_kept_still_grow_up_past_the_windows_top() {
    let mut heights = [50.0; 100];
    heights[9] = 1000.0;

    let (layout, _) = TestRows::of(&heights).from(anchored(10, 100.0, 0.0));

    assert_eq!(tops(&layout).iter().find(|(row, _)| *row == 10), Some(&(10, px(100.0))));
    assert_eq!(layout.top, at(9, 900.0), "as far into the row that grew as it grew");
    assert_eq!(layout.anchor, Some(Anchor { row: 10, top: px(100.0) }), "and the same row is kept still next");
}

#[test]
fn a_row_kept_still_too_short_to_reach_the_window_from_where_it_was_ends_at_the_windows_top() {
    let mut heights = [50.0; 100];
    heights[10] = 30.0;

    let (layout, _) = TestRows::of(&heights).from(anchored(10, -1500.0, 0.0));

    assert_eq!(layout.top, at(11, 0.0));
    assert_eq!(layout.anchor, Some(Anchor { row: 11, top: px(0.0) }), "the row it ends at is kept still next");
}

#[test]
fn a_row_kept_still_that_grows_stays_where_it_was_though_it_then_ends_below_the_bottom() {
    let mut heights = [100.0; 10];
    heights[9] = 400.0;

    let (layout, _) = TestRows::of(&heights).from(anchored(9, 200.0, 0.0));

    assert_eq!(tops(&layout).last(), Some(&(9, px(200.0))), "rather than going up 300 to end at the bottom");
    assert!(!layout.end_in_sight);
    assert_eq!(layout.anchor, Some(Anchor { row: 9, top: px(200.0) }), "and it's the row to keep still next");
}

#[test]
fn a_row_kept_still_that_shrinks_comes_down_with_the_rows_above_it_to_end_at_the_bottom() {
    let mut heights = [100.0; 10];
    heights[9] = 40.0;

    let (layout, _) = TestRows::of(&heights).from(anchored(9, 200.0, 0.0));

    assert_eq!(tops(&layout).last(), Some(&(9, px(260.0))), "rather than leaving 60 under the end");
    assert_eq!(layout.top, at(6, 40.0), "with what's above it brought down into the window");
    assert!(layout.end_in_sight);
}

#[test]
fn the_row_kept_still_next_is_the_first_to_show_whose_top_is_in_the_window() {
    let mut heights = [50.0; 100];
    (heights[11], heights[12]) = (0.0, 0.0);
    let (past_the_top, _) = TestRows::of(&heights).from(top(10, 20.0));
    let (kept, _) = TestRows::of(&heights).from(anchored(10, -20.0, 0.0));
    let (moved, _) = TestRows::of(&heights).from(anchored(10, -20.0, -10.0));
    heights[20] = 1000.0;
    let (filled, _) = TestRows::of(&heights).from(top(20, 200.0));

    assert_eq!(
        past_the_top.anchor,
        Some(Anchor { row: 13, top: px(30.0) }),
        "past the row reaching up, and those of no height"
    );
    assert_eq!(kept.anchor, Some(Anchor { row: 10, top: px(-20.0) }), "but the row kept still stays the one");
    assert_eq!(moved.anchor, Some(Anchor { row: 13, top: px(40.0) }), "until the list moves, and it's chosen again");
    assert_eq!(
        filled.anchor,
        Some(Anchor { row: 20, top: px(-200.0) }),
        "or the row at the top, if it fills the window"
    );
}

#[test]
fn it_stops_at_the_start_of_the_transcript_and_at_the_end() {
    let (before_the_start, _) = TestRows::of(&[50.0; 100]).from(moved(1, -500.0));
    let (past_the_end, _) = TestRows::of(&[50.0; 100]).from(top(98, 0.0));

    assert_eq!(before_the_start.top, Place::default());
    assert!(!before_the_start.end_in_sight);
    assert_eq!(past_the_end.top, at(94, 0.0));
    assert_eq!(past_the_end.rows.back().unwrap().bottom(), TALL);
    assert!(past_the_end.end_in_sight);
}

#[test]
fn a_row_that_hasnt_been_fetched_takes_its_room_and_draws_nothing() {
    let chat = TestRows { fetched_from: 5, ..TestRows::of(&[40.0; 12]) };

    let (layout, _) = chat.from(top(3, 0.0));

    assert_eq!(shown(&layout), [5, 6, 7, 8, 9, 10]);
    assert_eq!(tops(&layout).iter().find(|(row, _)| *row == 5), Some(&(5, px(80.0))), "below two that take 40 each");
    let unfetched: Vec<usize> = layout.rows.iter().filter(|row| !row.fetched).map(|row| row.row).collect();
    assert_eq!(unfetched, [0, 1, 2, 3, 4]);
}

#[test]
fn rows_of_no_height_are_passed_over() {
    let mut heights = [0.0; 60];
    (heights[0], heights[30], heights[59]) = (400.0, 400.0, 400.0);

    let (layout, _) = TestRows::of(&heights).from(top(45, 0.0));

    assert_eq!(layout.top, at(59, 0.0), "the next row with anything to show");
    assert!(!layout.end_in_sight, "which runs on past the window's bottom");
}

#[test]
fn no_rows_lay_out_as_nothing() {
    let (layout, _) = TestRows::of(&[]).from(Start::Latest);

    assert!(layout.rows.is_empty() && layout.end_in_sight);
}

#[test]
fn only_the_rows_that_show_are_left_drawn() {
    let (layout, drew) = TestRows::of(&[50.0; 100]).from(top(10, 20.0));

    // Row 10 from 20 px into it, down to the 20 px of row 16 above the window's bottom.
    assert_eq!(shown(&layout), [10, 11, 12, 13, 14, 15, 16]);
    assert!(drew.len() > 20, "though with no height known, every row laid out was drawn to find its height");
}

#[test]
fn a_row_out_of_the_window_whose_height_is_known_isnt_drawn() {
    let (layout, drew) = TestRows::measured(&[50.0; 100]).from(top(10, 20.0));
    let (following, drew_following) = TestRows::measured(&[50.0; 100]).from(Start::Latest);

    assert_eq!(drew, [10, 11, 12, 13, 14, 15, 16], "each row that shows, once");
    assert_eq!(shown(&layout), drew);
    assert_eq!(layout.rows.front().unwrap().row, 2, "the rows past the window's ends have their places all the same");
    assert_eq!(drew_following, [94, 95, 96, 97, 98, 99]);
    assert_eq!(shown(&following), drew_following);
}

#[test]
fn a_row_known_to_show_nothing_isnt_drawn_wherever_it_is() {
    let mut heights = [0.0; 500];
    (heights[0], heights[250], heights[499]) = (100.0, 100.0, 100.0);

    let (layout, drew) = TestRows::measured(&heights).from(top(0, 0.0));

    assert_eq!(drew, [0, 250, 499]);
    assert_eq!(shown(&layout), drew);
}

#[test]
fn a_row_whose_height_isnt_known_is_drawn_to_find_it_and_shown_only_in_the_window() {
    // One in the window and one a little below it have changed.
    let chat = TestRows { changed: vec![12, 20], ..TestRows::measured(&[50.0; 100]) };

    let (layout, drew) = chat.from(top(10, 0.0));

    assert_eq!(drew, [10, 11, 12, 13, 14, 15, 20]);
    assert_eq!(shown(&layout), [10, 11, 12, 13, 14, 15]);
}

#[test]
fn rows_that_move_into_the_window_at_an_end_of_the_transcript_are_drawn() {
    let (at_the_end, drew_at_the_end) = TestRows::measured(&[50.0; 100]).from(top(98, 0.0));
    let (at_the_start, drew_at_the_start) = TestRows::measured(&[50.0; 100]).from(moved(20, -5000.0));

    assert_eq!(shown(&at_the_end), [94, 95, 96, 97, 98, 99]);
    assert_eq!(drew_at_the_end, [94, 95, 96, 97, 98, 99], "each once");
    assert_eq!(shown(&at_the_start), [0, 1, 2, 3, 4, 5]);
    assert_eq!(drew_at_the_start, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn a_row_sent_to_the_bottom_ends_there_with_the_rows_before_it_above() {
    let (layout, _) = TestRows::of(&[50.0; 100]).from(Start::AtBottom { row: 40 });
    let unfetched = TestRows { fetched_from: 50, ..TestRows::of(&[50.0; 100]) };
    let (unfetched, _) = unfetched.from(Start::AtBottom { row: 40 });

    let ends = |layout: &Layout<()>| layout.rows.iter().find(|row| row.row == 40).map(LaidRow::bottom);
    assert_eq!(ends(&layout), Some(TALL));
    assert_eq!(layout.top, at(35, 0.0));
    assert_eq!(layout.last_in_sight, 40, "it's the last row in the window");
    assert!(!layout.end_in_sight);
    assert_eq!(ends(&unfetched), Some(TALL), "at the height it's guessed to be, until it's fetched");
    assert_eq!(unfetched.last_in_sight, 40);
}

#[test]
fn a_row_sent_to_the_bottom_that_is_taller_than_the_window_shows_from_its_start() {
    let mut heights = [50.0; 100];
    heights[40] = 500.0;

    let (layout, _) = TestRows::of(&heights).from(Start::AtBottom { row: 40 });

    assert_eq!(layout.top, at(40, 0.0));
    assert_eq!(layout.last_in_sight, 40);
}

#[test]
fn a_row_sent_to_the_bottom_near_the_start_stays_where_it_is_with_the_first_row_at_the_top() {
    let (layout, _) = TestRows::of(&[50.0; 100]).from(Start::AtBottom { row: 2 });

    assert_eq!(layout.top, Place::default());
    assert_eq!(tops(&layout).iter().find(|(row, _)| *row == 2), Some(&(2, px(100.0))));
    assert_eq!(layout.last_in_sight, 5, "and the rows below it fill the window");
}

#[test]
fn the_bottom_row_is_the_last_with_more_than_a_pixel_in_the_window() {
    // Row 16 starts 20 px above the window's bottom, and then half a pixel above it.
    let (layout, _) = TestRows::of(&[50.0; 100]).from(top(10, 20.0));
    let (nearly, _) = TestRows::of(&[50.0; 100]).from(top(10, 0.5));

    assert_eq!(layout.last_in_sight, 16);
    assert_eq!(nearly.last_in_sight, 15);
}

#[test]
fn the_working_set_includes_loaded_rows_across_empty_runs_and_the_buffer() {
    let mut heights = vec![0.0; 6001];
    for row in (0..6001).step_by(600) {
        heights[row] = 100.0;
    }
    let (layout, _) = TestRows::measured(&heights).from(top(2400, 0.0));

    assert_eq!(shown(&layout), [2400, 3000, 3600]);
    assert_eq!(layout.wanted(), 0..6001, "the 400-pixel buffer at both edges also stays loaded");
    assert!(layout.rows.iter().all(|row| row.fetched), "retention is reported even with nothing missing");
}

#[test]
fn a_filtered_run_takes_one_place_in_layout_from_either_side_and_from_inside() {
    for start in [Start::Latest, top(0, 0.0), top(3000, 0.0)] {
        let chat = TestRows { heights: vec![50.0; 6001], gap: Some(1..6000), ..TestRows::of(&[]) };
        let (layout, drawn) = chat.from(start);

        assert_eq!(drawn, [0, 6000]);
        assert_eq!(tops(&layout), [(0, px(0.0)), (1, px(50.0)), (6000, px(50.0))]);
        assert_eq!(layout.wanted(), 0..6001);
        assert!(layout.end_in_sight);
    }
}
