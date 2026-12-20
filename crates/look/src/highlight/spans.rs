use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::base::input::{Rope, RopeExt as _};
use gpui_kit::base::text::editor_host::CodeBlock;
use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::{HighlightStyle, SharedString};
use tree_sitter::{InputEdit, Point};

use super::colors::palette;
use super::languages::{self, resolve_language};

static READY: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HIGHLIGHTERS: RefCell<HashMap<SharedString, SyntaxHighlighter>> = RefCell::new(HashMap::new());
}

/// Each span of `code` that has a colour, by its byte range.
pub type Spans = Vec<(Range<usize>, HighlightStyle)>;

/// Off the main thread, at launch.
pub fn preload_highlighting() {
    languages::register();
    let _ = palette();
    READY.store(true, Ordering::Release);
}

/// Empty when the language has no Tree-sitter grammar.
pub fn highlight(language: &str, code: &str) -> Spans {
    if code.is_empty() {
        return Vec::new();
    }
    let Some(canonical) = resolve_language(language) else {
        return Vec::new();
    };
    HIGHLIGHTERS.with_borrow_mut(|cache| {
        let highlighter = cache.entry(canonical.clone()).or_insert_with(|| SyntaxHighlighter::new(canonical.as_ref()));
        let old_end_byte = highlighter.text().len();
        let old_end = highlighter.text().offset_to_point(old_end_byte);
        let rope = Rope::from_str(code);
        let new_end = rope.offset_to_point(code.len());
        let edit = InputEdit {
            start_byte: 0,
            old_end_byte,
            new_end_byte: code.len(),
            start_position: Point::new(0, 0),
            old_end_position: Point::new(old_end.row, old_end.column),
            new_end_position: Point::new(new_end.row, new_end.column),
        };
        highlighter.update(Some(edit), &rope, None);
        let mut out = Vec::new();
        for (range, style) in highlighter.styles(&(0..code.len()), palette()) {
            if style.color.is_some() {
                push_span(&mut out, range, style);
            }
        }
        out
    })
}

/// Nothing until [`preload_highlighting`] has finished, so the main thread never waits for it.
pub fn try_highlight(language: &str, code: &str) -> Option<Spans> {
    READY.load(Ordering::Acquire).then(|| highlight(language, code))
}

/// A block that names no language is left plain.
pub(crate) fn code_block(block: &CodeBlock) -> Spans {
    block.lang().map_or_default(|language| highlight(&language, &block.code()))
}

/// Joined to the one before when they touch and share a colour.
fn push_span(out: &mut Spans, range: Range<usize>, style: HighlightStyle) {
    if range.is_empty() {
        return;
    }
    if let Some((last, last_style)) = out.last_mut()
        && last.end == range.start
        && *last_style == style
    {
        last.end = range.end;
        return;
    }
    out.push((range, style));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_highlighted_only_once_the_syntaxes_are_ready() {
        assert!(try_highlight("rust", "fn main() {}").is_none(), "nothing has loaded them");
        preload_highlighting();

        let spans = try_highlight("rust", "fn main() {}").unwrap();

        assert_eq!(spans.first().map(|(range, _)| range.clone()), Some(0..2), "`fn` has a colour");
        assert!(spans.windows(2).all(|pair| pair[0].0.end <= pair[1].0.start), "in order, without overlapping");
    }

    #[test]
    fn a_code_block_is_in_the_colours_a_diff_is_and_plain_with_no_language() {
        let code = "fn main() {}\n";

        assert_eq!(code_block(&CodeBlock::from_code(code, Some("rust"))), highlight("rust", code));
        assert!(!highlight("rust", code).is_empty());
        assert!(code_block(&CodeBlock::from_code(code, None::<&str>)).is_empty());
    }

    #[test]
    fn a_diff_block_colours_whole_changed_lines_even_without_file_headers() {
        let code = " fn greet(\n-    name: String,\n+    name: &str,\n )";
        let colors = crate::Colors::dark();
        for language in ["diff", "patch"] {
            let spans = code_block(&CodeBlock::from_code(code, Some(language)));

            let coloured: Vec<_> = spans.into_iter().map(|(range, style)| (&code[range], style.color)).collect();
            assert_eq!(
                coloured,
                [("-    name: String,", Some(colors.removed)), ("+    name: &str,", Some(colors.added))],
                "{language}"
            );
        }
    }

    #[test]
    fn a_language_it_doesn_t_know_is_left_plain() {
        assert!(highlight("no-such-language", "anything").is_empty());
    }
}
