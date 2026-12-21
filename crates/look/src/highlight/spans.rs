use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::base::input::{Rope, RopeExt as _};
use gpui_kit::base::text::editor_host::CodeBlock;
use gpui_kit::component::highlighter::SyntaxHighlighter;
use gpui_kit::{HighlightStyle, Hsla, SharedString};
use tree_sitter::{InputEdit, Point};

use super::colors::palette;
use super::languages::{self, resolve_language};

/// A file can stay plain if colouring it would keep a background thread busy for more than half a second.
const FILE_BUDGET: Duration = Duration::from_millis(500);
/// Ask for styles a piece at a time to bound the temporary styles and check the clock between queries.
const QUERY_BYTES: usize = 64 * 1024;

static READY: AtomicBool = AtomicBool::new(false);

thread_local! {
    static HIGHLIGHTERS: RefCell<HashMap<SharedString, SyntaxHighlighter>> = RefCell::new(HashMap::new());
}

/// Each span of `code` that has a colour, by its byte range.
pub type Spans<T = HighlightStyle> = Vec<(Range<usize>, T)>;

/// Off the main thread, at launch.
pub fn preload_highlighting() {
    languages::register();
    let _ = palette();
    READY.store(true, Ordering::Release);
}

/// Empty when the language has no Tree-sitter grammar.
pub fn highlight(language: &str, code: &str) -> Spans {
    highlighted(language, code, None)
}

/// Files keep just the foreground colour. The editor only needs full styles for the lines in view.
/// A file that takes too long stays plain throughout.
pub fn highlight_file(language: &str, code: &str) -> Spans<Hsla> {
    highlighted(language, code, Some(Instant::now() + FILE_BUDGET))
}

fn highlighted<T: From<Hsla> + PartialEq>(language: &str, code: &str, deadline: Option<Instant>) -> Spans<T> {
    if code.is_empty() {
        return Vec::new();
    }
    let Some(canonical) = resolve_language(language) else {
        return Vec::new();
    };
    HIGHLIGHTERS.with_borrow_mut(|cache| {
        let highlighter = cache.entry(canonical.clone()).or_insert_with(|| SyntaxHighlighter::new(canonical.as_ref()));
        let spans = colour(highlighter, code, deadline);
        // Each thread would otherwise retain the last file and parse tree for every language. A cancelled
        // parser can also resume the previous parse when given different text.
        if spans.is_none() || (deadline.is_some() && code.len() > QUERY_BYTES) {
            cache.remove(&canonical);
        }
        spans.unwrap_or_default()
    })
}

fn colour<T: From<Hsla> + PartialEq>(
    highlighter: &mut SyntaxHighlighter,
    code: &str,
    deadline: Option<Instant>,
) -> Option<Spans<T>> {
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
    let remaining = deadline.map(|end| end.saturating_duration_since(Instant::now()));
    if remaining == Some(Duration::ZERO) || !highlighter.update(Some(edit), &rope, remaining) {
        return None;
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < code.len() {
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return None;
        }
        let end = if deadline.is_some() { code.floor_char_boundary(start + QUERY_BYTES) } else { code.len() };
        for (range, style) in highlighter.styles(&(start..end), palette()) {
            if let Some(color) = style.color {
                push_span(&mut out, range, T::from(color));
            }
        }
        start = end;
    }
    deadline.is_none_or(|end| Instant::now() < end).then_some(out)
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
fn push_span<T: PartialEq>(out: &mut Spans<T>, range: Range<usize>, style: T) {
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
    fn a_file_keeps_one_colour_across_a_query_boundary_inside_a_character() {
        let code = format!("+{}é{}\n-removed\n", "a".repeat(QUERY_BYTES - 2), "b".repeat(32));
        let spans = highlight_file("patch", &code);
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].0, 0..code.find('\n').unwrap());
        let expanded: Spans = spans.into_iter().map(|(range, color)| (range, color.into())).collect();
        assert_eq!(expanded, highlight("patch", &code));
    }

    #[test]
    fn an_expired_budget_leaves_the_file_plain_and_the_next_file_can_be_coloured() {
        let code = "+a line\n";
        assert!(highlighted::<Hsla>("patch", code, Some(Instant::now())).is_empty());
        assert!(!highlight_file("patch", code).is_empty());
    }

    #[test]
    fn a_language_it_doesn_t_know_is_left_plain() {
        assert!(highlight("no-such-language", "anything").is_empty());
    }
}
