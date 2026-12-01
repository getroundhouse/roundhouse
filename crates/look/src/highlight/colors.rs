//! The colour of each Tree-sitter highlight capture, from the roles in `look::Colors`.

use std::sync::OnceLock;

use gpui_kit::base::input::HighlightStyleResolver;
use gpui_kit::{HighlightStyle, Hsla};

use crate::Colors;

static PALETTE: OnceLock<Palette> = OnceLock::new();

pub(super) struct Palette(Colors);

impl HighlightStyleResolver for Palette {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let color = capture_color(name, &self.0)?;
        Some(HighlightStyle { color: Some(color), ..HighlightStyle::default() })
    }
}

pub(super) fn palette() -> &'static Palette {
    PALETTE.get_or_init(|| Palette(Colors::dark()))
}

/// The role in `look::Colors` for a Tree-sitter highlight capture name, or for the nearest name it's a part of, such as
/// `constant.numeric` for `constant.numeric.elm`. Grammars name their captures in two conventions, today's, such as
/// `keyword.conditional`, and an older one some still use, such as `conditional`, so both are here.
fn capture_color(name: &str, c: &Colors) -> Option<Hsla> {
    match name {
        "keyword" | "conditional" | "repeat" | "include" | "exception" => Some(c.code_keyword),
        "boolean"
        | "variable.special"
        | "type.builtin"
        | "type.qualifier"
        | "storageclass"
        | "tag"
        | "title"
        | "punctuation.list_marker"
        | "punctuation.special" => Some(c.code_storage),
        "comment" | "comment.doc" => Some(c.code_comment),
        "string" | "string.regex" | "string.special" | "text.code.span" | "text.literal" | "character" => {
            Some(c.code_string)
        }
        "string.escape" => Some(c.code_escape),
        "number" | "constant.numeric" | "float" => Some(c.code_number),
        "constant" | "string.special.symbol" | "variant" => Some(c.code_constant),
        "function" | "method" => Some(c.code_function),
        "type" | "constructor" | "enum" | "module" | "namespace" => Some(c.code_type),
        "variable" | "property" | "field" | "parameter" | "label" | "link_text" | "text.reference" => {
            Some(c.code_variable)
        }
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
        _ => name.rsplit_once('.').and_then(|(prefix, _)| capture_color(prefix, c)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_capture_in_the_older_convention_is_coloured_as_in_today_s() {
        let colors = Colors::dark();
        let same = [
            ("conditional", "keyword.conditional"),
            ("repeat", "keyword.repeat"),
            ("include", "keyword.import"),
            ("exception", "keyword.exception"),
            ("float", "number.float"),
            ("method", "function.method"),
            ("namespace", "module"),
            ("field", "variable.member"),
            ("parameter", "variable.parameter"),
        ];
        for (older, today) in same {
            assert!(capture_color(older, &colors).is_some(), "{older}");
            assert_eq!(capture_color(older, &colors), capture_color(today, &colors), "{older}");
        }
        assert_eq!(capture_color("parameter.builtin", &colors), Some(colors.code_variable), "by its prefix");
        assert_eq!(capture_color("constant.numeric.elm", &colors), Some(colors.code_number), "by its nearest prefix");
    }

    #[test]
    fn plain_punctuation_is_drawn_in_text_not_dark_plus_grey() {
        let colors = Colors::dark();
        assert_eq!(capture_color("operator", &colors), Some(colors.text));
        assert_eq!(capture_color("punctuation.bracket", &colors), Some(colors.text));
    }
}
