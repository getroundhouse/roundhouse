use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{AppContext as _, Context, Entity, Focusable as _, Pixels, Subscription, Window};

use crate::CodeView;

/// The width of the editor's scrollbar, which the find bar keeps clear of.
const SCROLLBAR: Pixels = gpui_kit::px(16.);

/// What's typed in the find bar, which is looked for as it's typed, since what's looked through is all here. What's
/// typed is the field's alone: the editor's search is set from it as the bar opens and as it changes, so a bar opened
/// again, empty, finds nothing.
pub(crate) struct Finder {
    pub(crate) field: Entity<InputState>,
    _typing: Subscription,
}

impl CodeView {
    /// Opens the find bar, or brings the focus back to it with what's in it selected, so typing replaces it.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding.is_none() {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder("Find in file"));
            let typing = cx.subscribe_in(&field, window, |t, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => t.look_for(cx),
                InputEvent::PressEnter { shift, .. } => t.find_next(!shift, window, cx),
                InputEvent::Focus | InputEvent::Blur => {}
            });
            self.finding = Some(Finder { field, _typing: typing });
            self.editor.update(cx, |editor, cx| super::room::make(editor, window, cx));
            self.look_for(cx);
        }
        if let Some(finding) = &self.finding {
            finding.field.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        }
        cx.notify();
    }

    /// The match after the one shown, or before it, round from the last to the first. With the bar closed, it opens
    /// it.
    pub fn find_next(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding.is_none() {
            return self.find(window, cx);
        }
        self.editor.update(cx, |editor, cx| {
            if forward {
                editor.next_search_match(cx)
            } else {
                editor.previous_search_match(cx)
            };
        });
        cx.notify();
    }

    /// The matches stop showing, and the keyboard goes back to the lines.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.finding.take().is_none() {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            editor.close_search(cx);
            super::room::take_away(editor, window, cx);
        });
        window.focus(&self.editor.focus_handle(cx), cx);
        cx.notify();
    }

    /// What the find bar says, while it's open.
    pub fn find_says(&self, cx: &gpui_kit::App) -> Option<String> {
        self.finding.as_ref()?;
        Some(self.found(cx).map_or_default(|found| found.said()))
    }

    /// The first match at or below the top of the view shows, as the chat's does.
    fn look_for(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = &self.finding else { return };
        let query = finding.field.read(cx).value();
        self.editor.update(cx, |editor, cx| {
            editor.set_search_query(query, true, cx);
            editor.reveal_search_match(cx);
        });
        cx.notify();
    }

    /// `None` until something has been looked for.
    fn found(&self, cx: &gpui_kit::App) -> Option<look::Found> {
        let search = self.editor.read(cx).search_session();
        let matches = &search.matcher;
        (!search.query.is_empty()).then(|| look::Found {
            shown: matches.current(),
            total: matches.len(),
            counted: look::Counted::All,
        })
    }

    pub(crate) fn find_bar(&self, cx: &mut Context<Self>) -> Option<look::FindBar> {
        let finding = self.finding.as_ref()?;
        let bar = look::find_bar(&finding.field, self.found(cx))
            .clear_right(SCROLLBAR + look::Space::Medium.size())
            .on_step(cx.listener(|t, step: &look::FindStep, window, cx| {
                t.find_next(*step == look::FindStep::Next, window, cx);
            }))
            .on_close(cx.listener(|t, (): &(), window, cx| t.close_find(window, cx)));
        Some(bar)
    }
}
