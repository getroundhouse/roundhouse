use gpui_kit::{AnyElement, Context, Focusable as _, IntoElement as _, ParentElement as _, SharedString};

use super::FileView;

impl FileView {
    pub(crate) fn set_machine(&mut self, machine: SharedString, cx: &mut Context<Self>) {
        if self.machine != machine {
            self.machine = machine;
            cx.notify();
        }
    }

    pub(super) fn outside_warning(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if !self.outside() {
            return None;
        }
        let bar = look::banner(look::BannerKind::Warning).id("outside-warning");
        let Some(lines) = self.contents.lines().cloned() else {
            return Some(bar.child("Outside this worktree").into_any_element());
        };
        if lines.read(cx).is_editable() {
            return Some(bar.child("Outside this worktree · Edits save when you leave the editor").into_any_element());
        }
        let edit = look::button("outside-edit", look::ButtonKind::Borderless, look::ControlSize::Small, "Edit file")
            .icon(gpui_kit::assets::IconName::Pencil)
            .on_click(cx.listener(move |t, _, window, cx| {
                if t.contents.lines() != Some(&lines) {
                    return;
                }
                t.source_here = true;
                lines.update(cx, |lines, cx| lines.set_editable(true, window, cx));
                window.focus(&lines.focus_handle(cx), cx);
                cx.notify();
            }));
        Some(bar.child("Outside this worktree · Read-only").answer(edit).into_any_element())
    }
}
