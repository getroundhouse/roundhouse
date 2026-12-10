use gpui_kit::base::input::EditorState;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{App, AppContext as _, Context, Entity, Focusable as _, Pixels, SharedString, Subscription, Window};

use super::order::{At, Matches, moved};
use crate::CodeView;
use crate::view::Edits;

/// The width of the editor's scrollbar, which the find bar keeps clear of.
const SCROLLBAR: Pixels = gpui_kit::px(16.0);

/// What's typed in the find bar, which is looked for as it's typed, since what's looked through is all here, and the
/// match shown. What's typed is the field's alone: the editors' search is set from it as the bar opens and as it
/// changes, so a bar opened again, empty, finds nothing.
pub(crate) struct Finder {
    pub(crate) field: Entity<InputState>,
    /// What was last looked for.
    looked_for: SharedString,
    shown: Option<Shown>,
    _typing: Subscription,
}

/// The match shown, by where it starts in its side's text, so it's found again once the text changes.
#[derive(Clone, Copy, Debug)]
struct Shown {
    side: usize,
    start: usize,
}

/// Opens the find bar, or brings the focus back to it with what's in it selected, so typing replaces it.
pub(crate) fn find(this: &mut CodeView, window: &mut Window, cx: &mut Context<CodeView>) {
    if this.finding.is_none() {
        let field = cx.new(|cx| InputState::new(window, cx).placeholder("Find in file"));
        let typing =
            cx.subscribe_in(&field, window, |t: &mut CodeView, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => look_for(t, cx),
                InputEvent::PressEnter { shift, .. } => find_next(t, !shift, window, cx),
                InputEvent::Blur => t.keyboard_may_have_left(window, cx),
                InputEvent::Focus => {}
            });
        this.finding = Some(Finder { field, looked_for: SharedString::default(), shown: None, _typing: typing });
        this.make_room(super::under_the_bar(window), window, cx);
        set_query(this, &SharedString::default(), cx);
    }
    if let Some(finder) = &mut this.finding {
        finder.field.update(cx, |field, cx| {
            field.focus(window, cx);
            field.select_all(window, cx);
        });
    }
    cx.notify();
}

/// The match after the one shown, or before it, round from the last to the first. With the bar closed, it opens it.
pub(crate) fn find_next(this: &mut CodeView, forward: bool, window: &mut Window, cx: &mut Context<CodeView>) {
    let Some(shown) = this.finding.as_ref().map(|finder| finder.shown) else { return find(this, window, cx) };
    let editors = this.editors();
    let next = {
        let matches = Matches::of(&editors, cx);
        let at = shown.and_then(|shown| matches.from(shown.side, shown.start));
        at.map_or_else(|| matches.first_below_the_top(), |at| matches.step(at, forward))
    };
    show(this, next, &editors, cx);
}

/// The match shown stays the one it was as the text of `side` changes by `edits`. Text shown in place of what was,
/// with no edits, is looked through from the top of the view.
pub(crate) fn text_put(this: &mut CodeView, side: usize, edits: Option<&Edits>, cx: &mut Context<CodeView>) {
    let Some(finder) = &mut this.finding else { return };
    let kept = finder.shown.and_then(|shown| match edits {
        Some(edits) if shown.side == side => Some(Shown { start: moved(shown.start, edits), ..shown }),
        None if shown.side == side => None,
        Some(_) | None => Some(shown),
    });
    let editors = this.editors();
    let at = {
        let matches = Matches::of(&editors, cx);
        kept.map_or_else(|| matches.first_below_the_top(), |shown| matches.from(shown.side, shown.start))
    };
    choose(this, at, &editors, cx);
}

/// The matches stop showing, and the keyboard goes back to the lines.
pub(crate) fn close_find(this: &mut CodeView, window: &mut Window, cx: &mut Context<CodeView>) {
    if this.finding.take().is_none() {
        return;
    }
    for editor in this.editors() {
        editor.update(cx, EditorState::close_search);
    }
    this.make_room(0, window, cx);
    window.focus(&this.focus_handle(cx), cx);
    cx.notify();
}

/// What the find bar says, while it's open.
pub(crate) fn find_says(this: &CodeView, cx: &App) -> Option<String> {
    let finder = this.finding.as_ref()?;
    Some(found(this, finder, cx).map_or_default(|found| found.said()))
}

/// The first match at or below the top of the view shows, as the chat's does. The field says it changed on Enter
/// too, which mustn't start the matches over.
fn look_for(this: &mut CodeView, cx: &mut Context<CodeView>) {
    let Some(finder) = &mut this.finding else { return };
    let query = finder.field.read(cx).value();
    if query != finder.looked_for {
        set_query(this, &query, cx);
    }
}

fn set_query(this: &mut CodeView, query: &SharedString, cx: &mut Context<CodeView>) {
    let Some(finder) = &mut this.finding else { return };
    finder.looked_for = query.clone();
    let editors = this.editors();
    for editor in &editors {
        editor.update(cx, |editor, cx| editor.set_search_query(query.clone(), true, cx));
    }
    let first = Matches::of(&editors, cx).first_below_the_top();
    show(this, first, &editors, cx);
}

/// `at` is the match shown, scrolled into view.
fn show(this: &mut CodeView, at: Option<At>, editors: &[Entity<EditorState>], cx: &mut Context<CodeView>) {
    choose(this, at, editors, cx);
    if let Some(at) = at {
        this.lead_with(at.side);
        editors[at.side].update(cx, EditorState::reveal_search_match);
    }
}

/// `at` is the match shown, in its editor, and no other editor shows one.
fn choose(this: &mut CodeView, at: Option<At>, editors: &[Entity<EditorState>], cx: &mut Context<CodeView>) {
    let start = at.and_then(|at| Matches::of(editors, cx).start(at));
    for (side, editor) in editors.iter().enumerate() {
        let ix = at.filter(|at| at.side == side).map(|at| at.ix);
        editor.update(cx, |editor, cx| editor.choose_search_match(ix, cx));
    }
    if let Some(finder) = &mut this.finding {
        finder.shown = at.zip(start).map(|(at, start)| Shown { side: at.side, start });
    }
    cx.notify();
}

/// `None` until something has been looked for.
fn found(this: &CodeView, finder: &Finder, cx: &App) -> Option<look::Found> {
    let editors = this.editors();
    let query = editors.first()?.read(cx).search_session().query.clone();
    let matches = Matches::of(&editors, cx);
    let shown = finder.shown.and_then(|shown| matches.from(shown.side, shown.start));
    (!query.is_empty()).then(|| look::Found {
        shown: shown.map(|at| matches.before(at)),
        total: matches.total(),
        counted: look::Counted::All,
    })
}

pub(crate) fn find_bar(this: &CodeView, cx: &mut Context<CodeView>) -> Option<look::FindBar> {
    let finder = this.finding.as_ref()?;
    let bar = look::find_bar(&finder.field, found(this, finder, cx))
        .clear_right(SCROLLBAR + look::Space::Medium.size())
        .on_step(cx.listener(|t: &mut CodeView, step: &look::FindStep, window, cx| {
            find_next(t, *step == look::FindStep::Next, window, cx);
        }))
        .on_close(cx.listener(|t: &mut CodeView, (): &(), window, cx| close_find(t, window, cx)));
    Some(bar)
}
