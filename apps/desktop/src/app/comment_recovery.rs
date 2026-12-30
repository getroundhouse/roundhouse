//! Once the file tab is gone, the workspace row still leads back to the current comment.

use client_ui::line_comment;
use gpui_kit::base::Popover;
use gpui_kit::component::h_flex;
use gpui_kit::{
    ClipboardItem, Context, InteractiveElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    Window, div, px,
};
use look::{ButtonKind, ControlSize, Space};
use protocol::client::chat_lists::WorkspaceRow;
use protocol::model::WorkspaceId;

use super::AppView;

impl AppView {
    pub(super) fn return_to_comment(
        &mut self,
        id: &WorkspaceId,
        attempt: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.panes.get(id).cloned() else { return };
        if pane.read(cx).comment_recovery_for(attempt, cx).is_none() {
            return;
        }
        self.notices.clear_comment(id);
        self.go_to(client_ui::Destination::Workspace(id.clone()), window, cx);
        pane.update(cx, |pane, cx| pane.show_comment(attempt, cx));
    }

    pub(crate) fn comment_warning(
        &self,
        workspace: &WorkspaceRow,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Popover> {
        let id = workspace.id.clone();
        let pane = self.panes.get(&id)?;
        let recovery = pane.read(cx).comment_recovery(cx)?;
        if selected && recovery.on_tab {
            return None;
        }
        let attempt = recovery.attempt;
        let title = recovery.title;
        let at = &recovery.draft.position;
        let location = format!("{} · {}", at.path, at.label());
        let text = recovery.draft.editor.text(cx);
        let pane = pane.downgrade();
        let trigger = look::glyph_button(
            format!("comment-warning-{id}"),
            ButtonKind::Borderless,
            ControlSize::Small,
            line_comment::warning(window, cx),
        )
        .accessibility_label(format!("{title} in {}. Show details", workspace.label()))
        .keeps_its_press();
        let details = crate::sidebar::warning_popover(format!("comment-details-{id}-{attempt}"), trigger, window, cx);
        let app = cx.weak_entity();
        Some(details.content(move |_, window, cx| {
            let dismiss = cx.weak_entity();
            let copy = look::button("copy-comment", ButtonKind::Quiet, ControlSize::Small, "Copy text").on_click(
                move |_, _, cx| {
                    if let Some(pane) = pane.upgrade()
                        && let Some(current) = pane.read(cx).comment_recovery_for(attempt, cx)
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(current.draft.editor.text(cx)));
                    }
                },
            );
            let show = look::button("show-comment", ButtonKind::Outlined, ControlSize::Small, "Show comment").on_click(
                move |_, window, cx| {
                    let _ = dismiss.update(cx, |state, cx| state.dismiss(window, cx));
                    let _ = app.update(cx, |app, cx| app.return_to_comment(&id, attempt, window, cx));
                },
            );
            let actions = h_flex().justify_end().gap(Space::Small).child(copy).child(show);
            let words = div().id("comment-text").max_h(px(160.0)).overflow_y_scroll().child(text);
            div().w(px(328.0)).child(line_comment::details(title, location, words, actions, window, cx))
        }))
    }
}
