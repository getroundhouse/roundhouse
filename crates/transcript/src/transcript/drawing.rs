use client_core::session_log::SessionLog;
use gpui_kit::{AnyElement, App, Context, ElementId, IntoElement, ParentElement as _, Render, Styled as _, Window};
use look::{LineText, Typeset as _};

use super::{Transcript, find};
use crate::list::Rows;
use crate::step_keys::with_step_keys;
use crate::texts::Of;

impl Transcript {
    /// A change in what the hub can open also applies to rows the list has already drawn.
    pub fn set_file_links(&mut self, files: crate::FileLinks, cx: &mut Context<Self>) {
        self.selection.file_links = Some(files);
        self.list.all_out_of_date();
        cx.notify();
    }

    /// Draws a frame's rows from the version of the log the transcript last caught up with.
    pub(super) fn frame_rows(
        &self,
        line_text: LineText,
        cx: &mut Context<Self>,
    ) -> impl Fn(usize, &Window, &mut App) -> Option<AnyElement> + 'static {
        let (model, log) = (self.model.clone(), self.log.clone());
        let shared = crate::rows::Shared {
            this: cx.weak_entity(),
            linked: self.linked.clone(),
            references: self.references.clone(),
            line_text,
            texts: self.texts.clone(),
            selection: self.selection.clone(),
            moving: self.moving.clone(),
            goal: self.goal.clone(),
        };
        let tail = self.list.row_count().saturating_sub(1);
        // The first diagnostic can start at the very top, with no earlier row to scroll under Find.
        let clear_find = self.find_bar_open() && model.borrow().diagnostics.is_some();
        move |ix, window, cx| {
            let row = crate::rows::render_row(&model, &log, &shared, crate::rows::Item { ix, tail }, window, cx)?;
            if ix == 0 && clear_find {
                return Some(gpui_kit::div().w_full().pt(look::FindBar::bottom()).child(row).into_any_element());
            }
            Some(row)
        }
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its rows leave room for the marks that move again as they're drawn.
        self.make_cards(window, cx);
        self.moving.draw_again();
        self.references.links.drawing(cx);
        let wanted = self.session.clone();
        let recorded = self.log.row_count();
        let line_text = LineText::new(window, cx);
        let row = self.frame_rows(line_text.clone(), cx);
        let room_under = crate::rows::room_under(&self.model.borrow());
        let (log, rows, finding) = (self.log.clone(), self.list.row_count(), self.find_bar_open());
        let rows = Rows {
            draw: move |ix, window: &mut Window, cx: &mut App| row(ix, window, cx),
            want: move |rows: std::ops::Range<usize>, unfetched: Option<usize>| {
                // This frame's tail isn't a log row. Before the first catch-up it's row 0, even if history has arrived
                // on the session's thread, and asking for it there would fetch the start of a chat opened at its end.
                if recorded > 0 {
                    wanted.want(rows.start..rows.end.min(recorded), unfetched.filter(|row| *row < recorded));
                }
            },
            row_of: move |of| row_of(&log, rows, of),
        };
        let id = ElementId::Name(self.list_id.clone().into());
        let in_view = move |visible| find::in_view(finding, visible);
        let rows = self.list.render(id, rows, in_view, room_under, window, cx);
        let bar = self.find_bar(cx);
        let review = self.review_image(room_under, cx);
        let chat = self.with_outline(rows.into_any_element(), line_text, window, cx).children(bar).children(review);
        // The list and pinned controls both know their positions now. The element takes a single listener.
        let (list, model, goal) = (self.list.clone(), self.model.clone(), self.goal.clone());
        let chat = chat.on_children_prepainted(move |_, _, cx| {
            if let Some(goal) = &goal {
                goal.after_draw(&list, cx);
            }
            model.borrow().questions.after_draw(&list, recorded, cx);
        });
        let chat = self.with_diagnostics(chat, window, cx);
        with_step_keys(self.selection.with_keys(chat), cx)
    }
}

pub(super) fn row_of(log: &SessionLog, rows: usize, of: Of) -> Option<usize> {
    match of {
        Of::Event(seq) => log.row_of(seq),
        Of::Head | Of::Tail | Of::Foot | Of::Document(_) => {
            rows.checked_sub(1).and_then(|tail| crate::rows::list_row_of(of, tail))
        }
    }
}

impl Transcript {
    fn review_image(&self, bottom: gpui_kit::Pixels, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let open = self.log.open_approvals(&self.model.borrow().approvals);
        let row = open
            .iter()
            .filter(|e| crate::rows::image_request(&e.body))
            .filter_map(|e| self.log.row_of(e.seq))
            .find(|row| !self.list.shows(*row))?;
        let colors = look::colors(cx);
        let action = look::button("review-image", look::ButtonKind::Outlined, look::ControlSize::Regular, "Review")
            .on_click(cx.listener(move |t, _, _, cx| {
                t.list.go_to_row(row);
                cx.notify();
            }));
        Some(
            gpui_kit::component::h_flex().absolute().bottom(bottom).left_0().right_0().justify_center().child(
                gpui_kit::component::h_flex()
                    .bg(colors.inset)
                    .gap(look::Space::Medium)
                    .px(look::Space::Large)
                    .py(look::Space::Small)
                    .child(gpui_kit::div().emphasis().text_color(colors.needs_you).child("Approval needed"))
                    .child("Change image script")
                    .child(action),
            ),
        )
    }
}
