//! The address is the prompt text. Only the view of it depends on the hub's current records.

use std::ops::Range;

use gpui_kit::component::input::{InlineToken, InputContent, InputEditsEvent, Rope, Textarea, TextareaState};
use gpui_kit::{
    App, ClipboardItem, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
};
use look::{ChipSize, Type};
use protocol::link::Link;
use protocol::model::WorkspaceId;

use super::Links;

pub(crate) fn copy_workspace(id: &WorkspaceId, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(Link::Workspace(id.clone()).to_string()));
}

fn boundary(c: char) -> bool {
    c.is_whitespace() || ",;![](){}<>\"'`“”‘’".contains(c)
}

const TRAILING: [char; 3] = ['.', ':', '?'];

/// Leave sentence punctuation outside the address in both the composer and the sent prompt.
pub fn in_text(text: &str) -> impl Iterator<Item = (Range<usize>, Link)> {
    let mut at = 0;
    text.split_inclusive(boundary).filter_map(move |word| {
        let start = at;
        at += word.len();
        if !Link::uses_scheme(word) {
            return None;
        }
        let url = word.trim_end_matches(boundary).trim_end_matches(TRAILING);
        Some((start..start + url.len(), url.parse().ok()?))
    })
}

fn token(url: &str) -> InlineToken {
    let url = SharedString::from(url.to_owned());
    InlineToken::new(url.clone(), url)
}

/// Restoring a draft replaces the whole input, without emitting an edit.
pub(crate) fn draft(text: impl Into<SharedString>) -> InputContent {
    let text = text.into();
    let mut content = InputContent::new(text.clone());
    if text.contains("://") {
        for (range, _) in in_text(&text) {
            let url = token(&text[range.clone()]);
            let Ok(next) = content.with_token(range, url) else { return InputContent::new(text.clone()) };
            content = next;
        }
    }
    content
}

/// A paste can contain several links. For single keystrokes, wait until the word ends so an unfinished ID
/// stays editable. The editor moves existing tokens with their text and restores them on undo.
pub(crate) fn edited(input: &mut TextareaState, event: &InputEditsEvent, cx: &mut Context<TextareaState>) {
    let Some((_, text)) = event.edits().last() else { return };
    // Each edit's offsets refer to the text after the preceding edit.
    let changed = event.edits().iter().fold(text.len()..0, |span, (edit, _)| {
        let end = edit.new_end_byte + span.end.saturating_sub(edit.old_end_byte);
        span.start.min(edit.start_byte)..end
    });
    let Some(range) = candidates(text, changed) else { return };
    let words = text.slice(range.clone()).to_string();
    let mut content = None;
    for (span, _) in in_text(&words) {
        let at = range.start + span.start..range.start + span.end;
        if input.tokens().iter().any(|held| held.range() == at) {
            continue;
        }
        let current = content.unwrap_or_else(|| input.content());
        let Ok(next) = current.with_token(at, token(&words[span])) else { return };
        content = Some(next);
    }
    if let Some(content) = content {
        // A selection or IME composition inside a link keeps it editable.
        let _ = input.set_tokens(content, cx);
    }
}

fn candidates(text: &Rope, changed: Range<usize>) -> Option<Range<usize>> {
    let inserted = text.slice(changed.clone());
    let mut chars = inserted.chars();
    let first = chars.next()?;
    if chars.next().is_none() && !boundary(first) && !TRAILING.contains(&first) {
        return None;
    }
    let mut start = changed.start;
    for c in text.chars_at(start).reversed().take_while(|c| !boundary(*c)) {
        start -= c.len_utf8();
    }
    let range = start..changed.end;
    text.slice(range.clone()).chunks().any(|part| part.contains(':')).then_some(range)
}

impl Links<()> {
    /// A title or status change redraws the view that holds the editor.
    pub fn for_editor<V: 'static>(cx: &Context<V>) -> Self {
        let view = cx.weak_entity();
        Self::new(
            move |_, cx| {
                let _ = view.update(cx, |_, cx| cx.notify());
            },
            |(), _| true,
        )
    }

    pub(crate) fn with_chips(&self, field: Textarea, window: &Window, cx: &App) -> Textarea {
        let references = self.clone();
        // The field centres its tokens. A regular chip uses body text, so its baseline is the one to match.
        let below_middle = |size: ChipSize| size.baseline(window, cx) - size.height(window) / 2.0;
        let shift = below_middle(ChipSize::Regular) - below_middle(ChipSize::Small);
        field.line_height(Type::Body.default_lines(window)).token(move |ctx, _, cx| {
            let url = ctx.token().text();
            let Some(chip) =
                url.parse().ok().and_then(|link| references.local(&link, (), cx).map(|r| r.draw(&link, url, None)))
            else {
                // A proposal's title can arrive after its link first comes into view.
                return div().max_w(ctx.available_width()).truncate().child(url.clone()).into_any_element();
            };
            div()
                .id(("prompt-link", ctx.range().start))
                .role(Role::Label)
                .aria_label(chip.name())
                .relative()
                .top(shift)
                .max_w(ctx.available_width())
                .child(chip.gives_way())
                .test_support()
                .into_any_element()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_in_a_sentence_keep_their_spelling_and_leave_punctuation_editable() {
        let text = "See 日 (roundhouse://workspace/w%2F1), then\nROUNDHOUSE://chat/c. \
            See roundhouse://project/p and roundhouse://proposal/d!";
        let links: Vec<_> = in_text(text).map(|(range, link)| (&text[range], link)).collect();
        assert_eq!(
            links,
            [
                ("roundhouse://workspace/w%2F1", Link::Workspace("w/1".into())),
                ("ROUNDHOUSE://chat/c", Link::Session("c".into())),
                ("roundhouse://project/p", Link::Project("p".into())),
                ("roundhouse://proposal/d", Link::Proposal("d".into())),
            ]
        );
        assert_eq!(draft(text).tokens().len(), 4);
    }

    #[test]
    fn bare_ids_other_links_and_malformed_addresses_stay_text() {
        let input = draft(
            "ws-1 roundhouse://unknown/c roundhouse://workspace/ roundhouse://workspace/bad% \
            roundhouse://workspace/w/extra roundhouse://workspace/w?q=1 https://example.org/roundhouse://workspace/w",
        );
        assert!(input.tokens().is_empty());
    }

    #[test]
    fn typing_checks_only_the_finished_word_and_a_paste_checks_its_own_text() {
        let before = "roundhouse://workspace/already-seen is in another paragraph.\n";
        let link = "roundhouse://chat/c";
        let word = Rope::from(format!("{before}{link} "));
        let space = before.len() + link.len();
        assert_eq!(candidates(&word, space - 1..space), None);
        assert_eq!(candidates(&word, space..space + 1), Some(before.len()..space + 1));
        assert_eq!(candidates(&word, before.len()..space), Some(before.len()..space));
        assert_eq!(candidates(&word, space..space), None);
    }
}
