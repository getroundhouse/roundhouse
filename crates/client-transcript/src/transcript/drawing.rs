use client_core::transcript_log::{Position, TranscriptLog};
use gpui_kit::{
    AnyElement, App, Context, ElementId, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window,
};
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
        let worktree = model
            .borrow()
            .records
            .workspace_detail(&self.workspace_id)
            .and_then(|workspace| workspace.path.clone())
            .map(SharedString::from);
        let tail = self.list.row_count().saturating_sub(1);
        let shared = crate::rows::Shared {
            tail,
            list: self.list.clone(),
            chat: self.chat_id.clone(),
            read_only: self.read_only,
            worktree,
            this: cx.weak_entity(),
            linked: self.linked.clone(),
            references: self.references.clone(),
            line_text,
            texts: self.texts.clone(),
            selection: self.selection.clone(),
            moving: self.moving.clone(),
            goal: self.goal.clone(),
            setup: self.setup.clone(),
            speaking: log.tail().speaking.clone(),
            hub: self.hub.clone(),
        };
        move |ix, window, cx| {
            let (row, parsing) = shared.texts.measuring(|| {
                let place = log.drawn(ix)?;
                Some(crate::rows::render_row(&model, &place, &shared, ix, window, cx))
            });
            // Scrolling back to a long reply starts a fresh parse. Keep its measured
            // space until then so one turn of the wheel cannot skip the entire reply.
            if parsing && let Some(height) = shared.list.row_height(ix) {
                return Some(gpui_kit::div().w_full().min_h(height).child(row?).into_any_element());
            }
            row
        }
    }
}

impl Render for Transcript {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its rows leave room for the marks that move again as they're drawn.
        self.make_cards(window, cx);
        self.make_server_cards(window, cx);
        self.moving.draw_again();
        self.references.links.drawing(cx);
        let want = self.window_request();
        let recorded = self.log.row_count();
        let line_text = LineText::new(window, cx);
        let row = self.frame_rows(line_text.clone(), cx);
        let room_under = crate::rows::room_under(&self.model.borrow());
        let (log, rows, finding) = (self.log.clone(), self.list.row_count(), self.find_bar_open());
        let rows = Rows {
            draw: move |ix, window: &mut Window, cx: &mut App| row(ix, window, cx),
            want,
            row_of: move |of| row_of(&log, rows, of),
        };
        let id = ElementId::Name(self.list_id.clone().into());
        let in_view = move |visible| find::in_view(finding, visible);
        let rows = self.list.render(id, rows, in_view, room_under, window, cx);
        let bar = self.find_bar(cx);
        let review = self.review_change(room_under, cx);
        let chat = self.with_outline(rows.into_any_element(), line_text, window, cx).children(bar).children(review);
        // The list and pinned controls both know their positions now. The element takes a single listener.
        let (list, model, goal) = (self.list.clone(), self.model.clone(), self.goal.clone());
        let this = cx.weak_entity();
        let chat = chat.on_children_prepainted(move |_, _, cx| {
            if let Some(goal) = &goal {
                goal.after_draw(&list, cx);
            }
            model.borrow().questions.after_draw(&list, recorded, cx);
            model.borrow().servers.after_draw(&list, recorded, cx);
            model.borrow().computers.after_draw(&list, cx);
            let _ = this.update(cx, Self::read_visible);
        });
        let chat = self.with_diagnostics(chat, window, cx);
        let chat = self.with_connection_warning(chat, window, cx);
        self.selection.with_menu(with_step_keys(self.selection.with_keys(chat), cx), window)
    }
}

pub(super) fn row_of(log: &TranscriptLog, rows: usize, of: Of) -> Option<usize> {
    match of {
        Of::Event(seq) => log.row_of(seq),
        Of::Head | Of::Tail | Of::Foot | Of::Document(_) => {
            rows.checked_sub(1).and_then(|tail| crate::rows::list_row_of(of, tail))
        }
    }
}

impl Transcript {
    fn review_change(&self, bottom: gpui_kit::Pixels, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let open = self.log.open_requests();
        let (row, change) = open.iter().find_map(|item| {
            let row = Position::of_place(item.order.position).row().filter(|row| !self.list.shows(*row))?;
            Some((row, crate::rows::settings_change(&item.body)?))
        })?;
        let colors = look::colors(cx);
        let action = look::button("review-change", look::ButtonKind::Outlined, look::ControlSize::Regular, "Review")
            .on_click(cx.listener(move |t, _, _, cx| {
                t.request_line(row);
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
                    .child(crate::rows::change_named(&change))
                    .child(action),
            ),
        )
    }
}
