use gpui_kit::{App, Context, WeakEntity};

use super::Transcript;
use super::drawing::row_of;
use crate::texts::Of;

impl Transcript {
    /// An image or a chip can change the height of every row that drew it, including a reply still being written.
    pub(crate) fn redraw_each(this: WeakEntity<Self>) -> impl Fn(Vec<Of>, &mut App) {
        move |drawers, cx| {
            let _ = this.update(cx, |transcript, cx| {
                for of in drawers {
                    transcript.redraw(of, cx);
                }
            });
        }
    }

    /// Whether the row that draws `of` shows in the window, rather than being drawn out of sight only to be measured.
    pub(crate) fn in_sight(&self, of: Of) -> bool {
        row_of(&self.log, self.list.row_count(), of).is_some_and(|row| self.list.shows(row))
    }

    /// Release a hidden transcript's chip subscriptions until it comes back into view.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if let Some(panel) = self.question()
            && panel.read(cx).links.set_shown(shown)
        {
            panel.update(cx, |_, cx| cx.notify());
        }
        if self.references.links.set_shown(shown) {
            // What it draws next is what it shows.
            cx.notify();
        }
    }
}
