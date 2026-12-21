use super::{Keeping, State};

impl State {
    pub(in crate::list) fn gap(&self, row: usize) -> Option<std::ops::Range<usize>> {
        let next = self.loaded.partition_point(|run| run.end <= row);
        if self.loaded.get(next).is_some_and(|run| run.contains(&row)) {
            return self.heights.gap(row);
        }
        let mut gap = self.heights.empty_estimate(row)?;
        if let Some(previous) = next.checked_sub(1) {
            gap.start = gap.start.max(self.loaded[previous].end);
        }
        if let Some(run) = self.loaded.get(next) {
            gap.end = gap.end.min(run.start);
        }
        Some(gap)
    }

    pub(in crate::list) fn reveal_by(&mut self, by: gpui_kit::Pixels) {
        if self.is_holding() {
            self.moved += by;
        } else {
            self.scroll_by(-by);
        }
    }

    pub(in crate::list) fn focus(&self) -> Option<usize> {
        match self.keeping {
            Keeping::Latest | Keeping::ToLatest(_) => None,
            Keeping::AtBottom { row, .. } => Some(row),
            Keeping::Held | Keeping::Place => Some(self.anchor.map_or(self.top.row, |anchor| anchor.row)),
        }
    }

    /// A queued prompt can change place between frames, even while the wheel is turning.
    /// Keep both its screen offset and any movement the next frame still has to apply.
    pub(in crate::list) fn relocate(&mut self, locate: impl Fn(usize) -> Option<usize>) {
        if self.is_following() || self.dragging.is_some() {
            return;
        }
        if let Some(anchor) = &mut self.anchor
            && let Some(row) = locate(anchor.row)
        {
            anchor.row = row;
        }
        if let Some(row) = locate(self.top.row) {
            self.top.row = row;
        }
        if let Keeping::AtBottom { row, prompt: None } = &mut self.keeping
            && let Some(now) = locate(*row)
        {
            *row = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::px;

    use super::super::tests::{at, lay_from, scrolled_to, session};
    use crate::list::layout::{Anchor, Start};

    #[test]
    fn a_moving_item_keeps_its_offset_and_the_next_turn_of_the_wheel() {
        let mut state = scrolled_to(100, 50.0, 10, 20.0);
        let mut anchor = Anchor { row: 11, top: px(30.0) };
        state.laid_out(at(10, 20.0), Some(anchor), false);
        state.scroll_by(px(8.0));
        state.relocate(|row| Some(row + 2));
        anchor.row = 13;
        assert_eq!(state.focus(), Some(13));
        assert_eq!(lay_from(&state), Start::Anchored { at: anchor, moved: px(-8.0) });
    }

    #[test]
    fn sliding_the_window_on_append_keeps_the_heights_of_rows_still_in_it() {
        let mut state = session(100, 50.0);
        state.set_rows(101, std::iter::once(1..101).collect());
        assert_eq!(state.kept(0), None);
        assert_eq!(state.kept(1), Some(px(50.0)));
        assert_eq!(state.kept(99), None, "the old tail is a saved row now");
        assert_eq!(state.kept(100), None);
    }

    #[test]
    fn filtered_places_need_no_measurements_and_take_no_room_on_the_scrollbar() {
        use client_core::session_log::SessionLog;
        use protocol::client::reader::{Body, Document};
        use protocol::fixtures::item;
        use protocol::model::Seq;

        let document = Document { chat: "chat".into(), child: None };
        let messages = [2, 60_000, 100_000].map(|n| item(Seq::new(n), Body::Unknown));
        let log = SessionLog::from_items(&document, messages.into());
        let mut state = super::State::new();
        state.set_log(&log);

        let visible = [0, 1, 59_999, 99_999, 100_000];
        assert_eq!(state.to_measure_out_of_sight(10), (visible.to_vec(), false));
        for row in visible {
            state.measured(row, px(40.0));
        }
        assert_eq!(state.heights.total(), px(200.0));
        assert_eq!(state.heights.above(80_000), px(120.0));
        assert_eq!(state.heights.row_at(px(120.0)), (99_999, px(0.0)));
        assert_eq!(state.to_measure_out_of_sight(10), (vec![], false));
        state.set_rows(100_001, std::iter::once(99_999..100_001).collect());
        assert_eq!(state.heights.total(), px(200.0));
        assert_eq!(state.measured_at.len(), 0);
        assert!(state.gap(20_000).unwrap().len() > 1000);
        state.set_rows(100_001, vec![20_000..20_002, 99_999..100_001]);
        assert_eq!(state.gap(19_999).unwrap().end, 20_000);
        assert_eq!(state.gap(20_000), None);
        assert_eq!(state.kept(20_000), None);
        state.measured(20_000, px(50.0));
        assert_eq!(state.heights.total(), px(250.0));
    }

    #[test]
    fn jumps_keep_the_selected_item_until_the_reader_returns_to_the_end() {
        let mut state = session(100, 50.0);
        assert_eq!(state.focus(), None);
        state.go_to_row_at_bottom(12);
        state.relocate(|row| Some(row + 9));
        assert_eq!(state.focus(), Some(21));
        state.go_to_latest();
        assert_eq!(state.focus(), None);
    }
}
