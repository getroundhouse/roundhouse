//! What appears under Output, shared by drawing and Find. Other clients can still use the whole result as text.

use client_core::calls::McpOutput;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, Hsla, ParentElement, Styled, Window, div};
use look::{ButtonKind, ControlSize, Lined as _, Side, Space, Type, Typeset as _};

use super::{Answer, Toggle, block};
use crate::find::Part;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::shown::Gather;

pub(super) struct Output<'a> {
    body: Vec<Piece<'a>>,
    control: Control<'a>,
    open: bool,
}

struct Piece<'a> {
    part: Part,
    text: &'a str,
    json: bool,
}

enum Control<'a> {
    None,
    Format,
    Data(&'a str),
}

impl<'a> Output<'a> {
    pub(super) fn of(answer: &'a Answer) -> Self {
        if let Some(output) = answer.mcp() {
            Self::mcp(output, answer.structured_open)
        } else {
            let body = answer
                .text_beside_images()
                .map(|text| Piece { part: Part::Output, text, json: false })
                .into_iter()
                .collect();
            Self { body, control: Control::None, open: false }
        }
    }

    fn mcp(output: &'a McpOutput, open: bool) -> Self {
        let mut body: Vec<_> = output
            .blocks()
            .enumerate()
            .map(|(i, (text, json))| Piece { part: Part::nth(Part::McpText, i), text, json })
            .collect();
        let control = match (body.as_mut_slice(), output.structured()) {
            (_, None) => Control::None,
            ([], Some(text)) => {
                body.push(Piece { part: Part::Structured, text, json: true });
                Control::None
            }
            ([piece], Some(text)) if output.repeats() => {
                if open {
                    *piece = Piece { part: Part::Structured, text, json: true };
                } else {
                    piece.part = Part::Original;
                }
                Control::Format
            }
            (_, Some(data)) => Control::Data(data),
        };
        Self { body, control, open }
    }

    pub(super) fn lines(&self) -> usize {
        let lines = self.body.iter().map(|piece| piece.text.lines().count()).sum::<usize>();
        match self.control {
            Control::Data(data) => lines + data.lines().count(),
            Control::None | Control::Format => lines,
        }
    }

    pub(super) fn shown(&self, key: &ItemKey, gather: &mut Gather) {
        for piece in &self.body {
            gather.plain(key, piece.part, &block::shown(piece.part, piece.text));
        }
        if let Control::Data(data) = self.control {
            gather.inside(key, Fold::Structured, |gather| {
                gather.plain(key, Part::Structured, data);
            });
        }
    }

    pub(super) fn standalone(&self, toggle: &Toggle, window: &Window, cx: &App) -> Div {
        block::frame(cx).when(matches!(self.control, Control::Format), |d| d.child(self.heading(toggle, window, cx)))
    }

    pub(super) fn heading(&self, toggle: &Toggle, window: &Window, cx: &App) -> Div {
        if !matches!(self.control, Control::Format) {
            return block::label("Output", window, cx);
        }
        let action = if self.open { "Show original" } else { "Show formatted" };
        h_flex()
            .px(Space::Medium)
            .pt(Space::XSmall)
            .justify_between()
            .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_faint).child("Output"))
            .child(self.button(toggle, action).stands_out(&[Side::Right]))
    }

    pub(super) fn draw(&self, frame: Div, toggle: &Toggle, color: Hsla, window: &Window, cx: &App) -> Div {
        let texts = self
            .body
            .iter()
            .map(|piece| block::styled_output(toggle, piece.part, piece.text, piece.json, color, window, cx));
        let frame = frame.children(texts);
        let Control::Data(data) = self.control else { return frame };
        let icon = if self.open { IconName::ChevronDown } else { IconName::ChevronRight };
        let button = self.button(toggle, "Structured data").icon(icon).stands_out(&[Side::Left]);
        let nested = v_flex().ml(Space::Medium).mb(Space::Small).child(h_flex().child(button)).when(self.open, |d| {
            let body = block::styled_output(toggle, Part::Structured, data, true, color, window, cx);
            d.child(div().ml(Space::Small).line_left(cx).child(body))
        });
        frame.child(nested)
    }

    fn button(&self, toggle: &Toggle, label: &'static str) -> look::Button {
        let (this, key, seq, open) = (toggle.shared.this.clone(), toggle.key.clone(), toggle.seq, self.open);
        look::button(key.element("toggle-structured"), ButtonKind::Quiet, ControlSize::Small, label).on_click(
            move |_, _, cx| {
                let _ = this.update(cx, |t, cx| t.set_open(seq, key.clone(), Fold::Structured, !open, cx));
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::output::McpContent;
    use serde_json::json;

    use super::{Control, McpOutput, Output, Part, block};

    fn text(text: &str) -> McpContent {
        McpContent::Text { text: text.into() }
    }

    #[test]
    fn original_preserves_the_text_including_whitespace_and_escapes() {
        let original = "  { \"name\": \"North\\u0020Park\" }\n";
        let content = [text(original)];
        let data = json!({"name": "North Park"});

        let prepared = McpOutput::new(&content, Some(&data));
        let result = Output::mcp(&prepared, false);

        assert!(matches!(result.control, Control::Format));
        let [piece] = result.body.as_slice() else { panic!() };
        assert_eq!(piece.part, Part::Original);
        assert_eq!(block::shown(piece.part, piece.text), original);
    }

    #[test]
    fn a_single_field_needs_no_control() {
        let data = json!({"next_page": 2});
        let content = [text(r#"{"next_page":2}"#)];

        let data_only = McpOutput::new(&[], Some(&data));
        let text_only = McpOutput::new(&content, None);
        let structured = Output::mcp(&data_only, true);
        let text = Output::mcp(&text_only, true);

        assert!(matches!(structured.control, Control::None));
        assert!(matches!(text.control, Control::None));
        assert_eq!(structured.body[0].part, Part::Structured);
        assert_eq!(text.body[0].part, Part::McpText(0));
    }

    #[test]
    fn different_values_and_partial_matches_keep_the_data_under_the_text() {
        let data = json!({"platform": 4});
        for content in [
            vec![text(r#"{"platform":5}"#)],
            vec![text(r#"{"platform":4} changed"#)],
            vec![text("The train moved."), text(r#"{"platform":4}"#)],
            vec![McpContent::Resource { uri: "file:///timetable".into(), text: None }, text("Updated.")],
            vec![McpContent::Resource { uri: "file:///timetable".into(), text: Some(data.to_string()) }],
        ] {
            let prepared = McpOutput::new(&content, Some(&data));
            let result = Output::mcp(&prepared, true);

            assert!(matches!(result.control, Control::Data(value) if Some(value) == prepared.structured()));
            assert_eq!(result.body.len(), content.len());
            for (index, piece) in result.body.iter().enumerate() {
                assert_eq!(piece.part, Part::nth(Part::McpText, index));
            }
        }
    }
}
