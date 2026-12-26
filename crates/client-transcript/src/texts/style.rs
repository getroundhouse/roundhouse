use gpui_kit::base::TextViewStyle;
use gpui_kit::base::text::editor_host::RenderContext;
use gpui_kit::{FontWeight, HighlightStyle, Overflow, StyleRefinement, Styled as _, Window};
use look::{Space, Width};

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

    pub(super) fn apply(self, context: RenderContext, window: &Window) -> RenderContext {
        let style = self.styled(context.style().clone(), Width::of(window), window.text_style().font_weight);
        context.with_style(style)
    }

    fn styled(self, style: TextViewStyle, width: Width, inherited: FontWeight) -> TextViewStyle {
        let mut table = style.table().clone();
        table.overflow.x = Some(Overflow::Scroll);
        let padding = match width {
            Width::Compact => Space::Small,
            Width::Regular | Width::Wide => Space::Medium,
        };
        // Line up the first lines across a row even when one cell wraps.
        let cell = style.table_cell().clone().justify_start().px(padding);
        let style = style
            .with_inline_code_scale(look::INLINE_CODE)
            .with_paragraph_gap(look::PARAGRAPH_GAP)
            .with_list_item_gap(look::LIST_ITEM_GAP)
            .with_heading_scales(look::MARKDOWN_HEADINGS)
            .with_table(table)
            .with_table_cell(cell);
        // The kit applies this style over bold, so an empty style would make thoughts bold too.
        let weight = match self {
            Self::Markdown => look::STRONG,
            Self::Thinking => inherited,
        };
        let style = style.with_strong(HighlightStyle { font_weight: Some(weight), ..HighlightStyle::default() });
        match self {
            Self::Markdown => style.with_heading(|_| StyleRefinement::default().font_weight(look::STRONG)),
            Self::Thinking => style,
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::base::TextViewStyle;
    use gpui_kit::{FontWeight, HighlightStyle, Overflow, WhiteSpace};
    use look::{Space, Width};

    use super::Style;

    #[test]
    fn tables_wrap_and_scroll_at_every_width() {
        for width in Width::ALL {
            for kind in [Style::Markdown, Style::Thinking] {
                let style = kind.styled(TextViewStyle::default(), width, FontWeight::NORMAL);
                assert_eq!(style.table().overflow.x, Some(Overflow::Scroll));
                let cell = style.table_cell();
                assert_ne!(cell.text.white_space, Some(WhiteSpace::Nowrap));
                let padding = if width == Width::Compact { Space::Small } else { Space::Medium };
                assert_eq!(cell.padding.left, Some(padding.into()));
                assert_eq!(cell.padding.right, cell.padding.left);
            }
        }
    }

    #[test]
    fn what_the_agent_marks_strong_and_its_headings_are_semibold() {
        let style = Style::Markdown.styled(TextViewStyle::default(), Width::Wide, FontWeight::NORMAL);

        let strong = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..HighlightStyle::default() };
        assert!(style == style.clone().with_strong(strong));
        for level in 1..=6 {
            assert_eq!(style.heading(level).text.font_weight, Some(FontWeight::SEMIBOLD), "a heading of level {level}");
        }
    }

    #[test]
    fn inline_code_paragraphs_a_lists_items_and_headings_are_as_look_has_them() {
        for kind in [Style::Markdown, Style::Thinking] {
            let given = TextViewStyle::default().with_inline_code_scale(1.0).with_list_item_gap(1.0);
            let style = kind.styled(
                given.with_paragraph_gap(gpui_kit::rems(1.0)).with_heading_scales([1.0; 6]),
                Width::Wide,
                FontWeight::NORMAL,
            );

            let drawn = (style.inline_code_scale(), style.paragraph_gap(), style.list_item_gap());
            assert_eq!(drawn, (look::INLINE_CODE, look::PARAGRAPH_GAP, look::LIST_ITEM_GAP));
            let headings: Vec<f32> = (1..=6).map(|level| style.heading_scale(level)).collect();
            assert_eq!(headings, look::MARKDOWN_HEADINGS);
        }
    }

    #[test]
    fn a_thought_keeps_the_weight_around_it_where_it_asks_for_bold() {
        for inherited in [FontWeight::NORMAL, FontWeight::MEDIUM] {
            let style = Style::Thinking.styled(TextViewStyle::default(), Width::Wide, inherited);
            let strong = HighlightStyle { font_weight: Some(inherited), ..HighlightStyle::default() };
            assert!(style == style.clone().with_strong(strong));
        }
    }
}
