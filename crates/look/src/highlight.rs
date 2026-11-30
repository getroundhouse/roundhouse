//! Syntax highlighting for the diff, the transcript's tool calls and the code blocks of every text the kit draws, with
//! Tree-sitter through `gpui-kit`, in Visual Studio's Dark+ with each of its colours taken from the role that stands
//! for it in `look::Colors`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::base::input::{HighlightStyleResolver, Rope, RopeExt as _};
use gpui_kit::base::text::editor_host::CodeBlock;
use gpui_kit::component::highlighter::{LanguageConfig, LanguageRegistry, SyntaxHighlighter};
use gpui_kit::{HighlightStyle, Hsla, SharedString};
use tree_sitter::{InputEdit, Point};

use crate::Colors;

static PALETTE: OnceLock<Palette> = OnceLock::new();
/// Whether [`preload_highlighting`] has finished, so highlighting won't wait on anything.
static READY: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// One Tree-sitter parser and compiled highlight query per language on each thread.
    static HIGHLIGHTERS: RefCell<HashMap<SharedString, SyntaxHighlighter>> = RefCell::new(HashMap::new());
}

/// Each span of `code` that has a colour, by its byte range.
pub type Spans = Vec<(Range<usize>, HighlightStyle)>;

struct Palette(Colors);

impl HighlightStyleResolver for Palette {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let color = capture_color(name, &self.0)?;
        Some(HighlightStyle { color: Some(color), ..HighlightStyle::default() })
    }
}

fn palette() -> &'static Palette {
    PALETTE.get_or_init(|| Palette(Colors::dark()))
}

/// The role in `look::Colors` for a Tree-sitter highlight capture name.
fn capture_color(name: &str, c: &Colors) -> Option<Hsla> {
    match name {
        "keyword" => Some(c.code_keyword),
        "boolean"
        | "variable.special"
        | "type.builtin"
        | "tag"
        | "title"
        | "punctuation.list_marker"
        | "punctuation.special" => Some(c.code_storage),
        "comment" | "comment.doc" => Some(c.code_comment),
        "string" | "string.regex" | "string.special" | "text.code.span" | "text.literal" => Some(c.code_string),
        "string.escape" => Some(c.code_escape),
        "number" => Some(c.code_number),
        "constant" | "string.special.symbol" | "variant" => Some(c.code_constant),
        "function" => Some(c.code_function),
        "type" | "constructor" | "enum" => Some(c.code_type),
        "variable" | "property" | "label" | "link_text" | "text.reference" => Some(c.code_variable),
        "attribute" => Some(c.code_attribute),
        "tag.doctype" => Some(c.code_tag),
        "preproc" => Some(c.code_preprocessor),
        "link_uri" | "text.uri" => Some(c.link),
        "operator"
        | "primary"
        | "embedded"
        | "emphasis"
        | "emphasis.strong"
        | "hint"
        | "predictive"
        | "punctuation"
        | "punctuation.bracket"
        | "punctuation.delimiter" => Some(c.text),
        _ => name.split_once('.').and_then(|(prefix, _)| capture_color(prefix, c)),
    }
}

/// Warms the language registry and theme off the main thread at launch.
pub fn preload_highlighting() {
    let _ = LanguageRegistry::singleton();
    let _ = palette();
    READY.store(true, Ordering::Release);
}

/// The colours for `code` as `language`. Empty when the language has no Tree-sitter grammar.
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

/// The colours for `code`, as [`highlight`] gives them, or nothing until [`preload_highlighting`] has finished, so
/// the main thread never waits for it.
pub fn try_highlight(language: &str, code: &str) -> Option<Spans> {
    READY.load(Ordering::Acquire).then(|| highlight(language, code))
}

/// The colours for a code block in a text the kit draws, such as a reply's, as [`highlight`] gives them, so code is in
/// the same colours there as in a diff. A block that names no language is left plain.
pub(crate) fn code_block(block: &CodeBlock) -> Spans {
    block.lang().map_or_default(|language| highlight(&language, &block.code()))
}

/// What to highlight a file as, by its path: its extension, or its whole name for one like `Makefile`.
pub fn language(path: &str) -> &str {
    let name = path.rsplit('/').find(|part| !part.is_empty()).unwrap_or(path);
    name.rsplit_once('.').map_or(name, |(_, extension)| extension)
}

/// The canonical registered Tree-sitter language name for `language`, a file's extension or what a code block's fence
/// names, or `None` when no grammar is registered for it.
fn resolve_language(language: &str) -> Option<SharedString> {
    let registry = LanguageRegistry::singleton();
    let lower = language.to_ascii_lowercase();
    let alias = match lower.as_str() {
        "shell" | "zsh" | "fish" | "console" => "bash",
        "c#" => "csharp",
        "h" => "c",
        "hpp" | "hh" | "hxx" | "cc" | "cxx" | "metal" => "cpp",
        "mjs" | "cjs" | "jsx" => "javascript",
        "mts" | "cts" => "typescript",
        "pyi" => "python",
        "mk" | "gnumakefile" => "make",
        "htm" => "html",
        "sass" | "less" => "css",
        "patch" => "diff",
        "exs" => "elixir",
        "rhtml" => "erb",
        "gql" => "graphql",
        "jsonl" | "ndjson" => "json",
        _ => lower.as_str(),
    };
    [language, lower.as_str(), alias]
        .into_iter()
        .find_map(|token| registry.language(token))
        .filter(LanguageConfig::has_grammar)
        .map(|config| config.name)
}

/// Adds a span, joined to the one before when they touch and share a colour.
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

        assert_eq!(spans.first().map(|(range, _)| range.clone()), Some(0..2), "`fn` has a colour of its own");
        assert!(spans.windows(2).all(|pair| pair[0].0.end <= pair[1].0.start), "in order, without overlapping");
    }

    #[test]
    fn a_file_is_highlighted_by_its_extension_or_its_name() {
        assert_eq!(language("/workspaces/aspen/src/signal.rs"), "rs");
        assert_eq!(language("crates/look/src/theme.json"), "json");
        assert_eq!(language("/workspaces/aspen/Makefile"), "Makefile");
    }

    #[test]
    fn a_code_block_is_in_the_colours_a_diff_is_and_plain_with_no_language() {
        let code = "fn main() {}\n";

        assert_eq!(code_block(&CodeBlock::from_code(code, Some("rust"))), highlight("rust", code));
        assert!(!highlight("rust", code).is_empty());
        assert!(code_block(&CodeBlock::from_code(code, None::<&str>)).is_empty());
    }

    #[test]
    fn a_language_is_found_by_what_a_code_fence_calls_it() {
        let found = |language| resolve_language(language).map(|name| name.to_string());

        assert_eq!(found("tsx"), Some("tsx".into()), "by its own extension, not as plain TypeScript");
        assert_eq!(found("Python"), Some("python".into()), "by its name, whatever its case");
        for language in ["csharp", "c#", "jsonc", "mdx", "ejs", "make", "Makefile", "shell", "zsh", "md"] {
            assert!(found(language).is_some(), "{language}");
        }
    }

    #[test]
    fn every_code_role_is_used_by_a_tree_sitter_capture() {
        let colors = Colors::dark();
        let captures = [
            "keyword",
            "boolean",
            "comment",
            "string",
            "string.escape",
            "number",
            "constant",
            "function",
            "type",
            "variable",
            "attribute",
            "tag.doctype",
            "preproc",
        ];
        let used: Vec<Hsla> = captures.iter().filter_map(|name| capture_color(name, &colors)).collect();
        let code = colors.roles().into_iter().filter(|role| role.group == "Code");
        let unused: Vec<_> = code.filter(|role| !used.contains(&role.color)).map(|role| role.name).collect();
        assert!(unused.is_empty(), "roles for code that no Tree-sitter capture maps to: {unused:?}");
    }

    #[test]
    fn plain_punctuation_is_drawn_in_text_not_dark_plus_grey() {
        let colors = Colors::dark();
        assert_eq!(capture_color("operator", &colors), Some(colors.text));
        assert_eq!(capture_color("punctuation.bracket", &colors), Some(colors.text));
    }

    #[test]
    fn a_language_it_doesn_t_know_is_left_plain() {
        assert!(highlight("no-such-language", "anything").is_empty());
    }
}
