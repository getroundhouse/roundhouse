use std::borrow::Cow;

use crate::Part;
use crate::calls::{Answer, McpOutput};

/// The renderer draws longer outputs as a log, shaping only the lines on screen.
pub const LOG_BLOCK_ABOVE: usize = 16 * 1024;

/// Keeps one very long line from costing more than the screen can show.
pub const MAX_LINE_BYTES: usize = 2000;

/// Borrowed when no line is that long, which is almost always.
pub fn log_text(text: &str) -> Cow<'_, str> {
    if text.split('\n').all(|line| line.len() <= MAX_LINE_BYTES) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(text.split('\n').map(cut).collect::<Vec<_>>().join("\n"))
}

fn cut(line: &str) -> &str {
    &line[..line.floor_char_boundary(MAX_LINE_BYTES)]
}

pub fn output_text(text: &str) -> Cow<'_, str> {
    if text.len() > LOG_BLOCK_ABOVE { log_text(text) } else { Cow::Borrowed(text.trim_end()) }
}

/// Show original keeps even the whitespace after the JSON.
pub fn shown(part: Part, text: &str, excerpt: bool) -> Cow<'_, str> {
    if excerpt || matches!(part, Part::Original | Part::Structured) {
        Cow::Borrowed(text)
    } else if matches!(part, Part::McpText(_)) {
        Cow::Borrowed(text.trim_end())
    } else {
        output_text(text)
    }
}

pub struct Output<'a> {
    pub body: Vec<Piece<'a>>,
    pub control: Control<'a>,
    pub open: bool,
}

pub struct Piece<'a> {
    pub part: Part,
    pub text: &'a str,
    pub json: bool,
}

pub enum Control<'a> {
    None,
    Format,
    Data(&'a str),
}

impl<'a> Output<'a> {
    pub fn of<I>(answer: &'a Answer<'_, I>) -> Self {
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

    pub fn lines(&self) -> usize {
        let lines = self.body.iter().map(|piece| piece.text.lines().count()).sum::<usize>();
        match self.control {
            Control::Data(data) => lines + data.lines().count(),
            Control::None | Control::Format => lines,
        }
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::output::McpContent;
    use serde_json::json;

    use super::{Control, McpOutput, Output, Part, shown};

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
        assert_eq!(shown(piece.part, piece.text, false), original);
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
