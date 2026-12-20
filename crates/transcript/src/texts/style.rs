use gpui_kit::base::TextViewStyle;
use gpui_kit::base::text::editor_host::RenderContext;
use gpui_kit::{HighlightStyle, StyleRefinement, Styled as _};

use crate::find::Part;

/// Strong is `look::STRONG`, semibold, where the kit draws it bold. A thought keeps the surrounding weight even where
/// its Markdown asks for bold, so its progress notes stay quieter than the answer.
#[derive(Clone, Copy)]
pub(crate) enum Style {
    Markdown,
    Thinking,
}

impl Style {
    pub(crate) fn for_part(part: Part) -> Self {
        if part == Part::Thinking { Self::Thinking } else { Self::Markdown }
    }

    pub(super) fn apply(self, context: RenderContext) -> RenderContext {
        let style = self.styled(context.style().clone());
        context.with_style(style)
    }

    fn styled(self, style: TextViewStyle) -> TextViewStyle {
        let style = style
            .with_inline_code_scale(look::INLINE_CODE)
            .with_paragraph_gap(look::PARAGRAPH_GAP)
            .with_list_item_gap(look::LIST_ITEM_GAP)
            .with_heading_scales(look::MARKDOWN_HEADINGS)
            // A cell's text starts at the top of its row, where the kit centres it, so the first lines of a row's cells
            // read straight across, as a comparison's do.
            .with_table_cell(StyleRefinement::default().justify_start());
        match self {
            Self::Markdown => {
                let strong = HighlightStyle { font_weight: Some(look::STRONG), ..HighlightStyle::default() };
                style.with_strong(strong).with_heading(|_| StyleRefinement::default().font_weight(look::STRONG))
            }
            Self::Thinking => style.with_strong(HighlightStyle::default()),
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::FontWeight;
    use gpui_kit::base::TextViewStyle;

    use super::Style;

    #[test]
    fn what_the_agent_marks_strong_and_its_headings_are_semibold() {
        let style = Style::Markdown.styled(TextViewStyle::default());

        assert_eq!(style.strong().font_weight, Some(FontWeight::SEMIBOLD));
        for level in 1..=6 {
            assert_eq!(style.heading(level).text.font_weight, Some(FontWeight::SEMIBOLD), "a heading of level {level}");
        }
    }

    #[test]
    fn inline_code_paragraphs_a_lists_items_and_headings_are_as_look_has_them() {
        for kind in [Style::Markdown, Style::Thinking] {
            let given = TextViewStyle::default().with_inline_code_scale(1.0).with_list_item_gap(1.0);
            let style = kind.styled(given.with_paragraph_gap(gpui_kit::rems(1.0)).with_heading_scales([1.0; 6]));

            let drawn = (style.inline_code_scale(), style.paragraph_gap(), style.list_item_gap());
            assert_eq!(drawn, (look::INLINE_CODE, look::PARAGRAPH_GAP, look::LIST_ITEM_GAP));
            let headings: Vec<f32> = (1..=6).map(|level| style.heading_scale(level)).collect();
            assert_eq!(headings, look::MARKDOWN_HEADINGS);
        }
    }

    #[test]
    fn a_thought_keeps_the_weight_around_it_where_it_asks_for_bold() {
        let style = Style::Thinking.styled(TextViewStyle::default());

        assert_eq!(style.strong().font_weight, None);
    }
}
