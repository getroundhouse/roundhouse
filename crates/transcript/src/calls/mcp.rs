//! The CLI reads a single text. A chat can read each field from the same string, even when a block itself
//! contains newlines or repeats the structured value.

use std::ops::Range;

use protocol::capability::calls::output::McpContent;
use serde_json::Value;
use serde_json::value::RawValue;

#[derive(Debug)]
pub struct McpOutput {
    text: String,
    blocks: Vec<Block>,
    structured: Option<Range<usize>>,
    repeats: bool,
}

#[derive(Debug)]
struct Block {
    bytes: Range<usize>,
    json: bool,
}

/// Printing the whole result needs neither JSON validation nor a record of the field boundaries.
pub(super) fn plain(content: &[McpContent], structured: Option<&Value>) -> String {
    join(content, structured, |_, _| {}).0
}

fn join(
    content: &[McpContent],
    structured: Option<&Value>,
    mut record: impl FnMut(&McpContent, Range<usize>),
) -> (String, Option<Range<usize>>) {
    let mut text = String::new();
    let mut first = true;
    let mut append = |part: &str| {
        if !first {
            text.push('\n');
        }
        first = false;
        let start = text.len();
        text.push_str(part);
        start..text.len()
    };
    for block in content {
        let part = match block {
            McpContent::Text { text } => text,
            McpContent::Resource { uri, text } => text.as_ref().unwrap_or(uri),
            McpContent::Image { .. } | McpContent::Other { .. } | McpContent::Unknown => continue,
        };
        let bytes = append(part);
        if !part.trim().is_empty() {
            record(block, bytes);
        }
    }
    let data = structured.map(|data| append(&serde_json::to_string_pretty(data).unwrap_or_default()));
    (text, data)
}

impl McpOutput {
    pub fn new(content: &[McpContent], structured: Option<&Value>) -> Self {
        let mut blocks = Vec::new();
        let mut single_text = false;
        let (text, data) = join(content, structured, |block, bytes| {
            single_text = blocks.is_empty() && matches!(block, McpContent::Text { .. });
            blocks.push(Block { bytes, json: false });
        });
        let mut repeats = false;
        if let ([block], Some(value)) = (blocks.as_mut_slice(), structured)
            && single_text
        {
            if let Ok(parsed) = serde_json::from_str::<Value>(&text[block.bytes.clone()]) {
                block.json = true;
                repeats = parsed == *value;
            }
        } else {
            for block in &mut blocks {
                block.json = serde_json::from_str::<&RawValue>(&text[block.bytes.clone()]).is_ok();
            }
        }
        Self { text, blocks, structured: data, repeats }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Nonblank texts and resources, in order, with whether each is JSON.
    pub fn blocks(&self) -> impl ExactSizeIterator<Item = (&str, bool)> {
        self.blocks.iter().map(|block| (&self.text[block.bytes.clone()], block.json))
    }

    pub fn structured(&self) -> Option<&str> {
        self.structured.as_ref().map(|bytes| &self.text[bytes.clone()])
    }

    /// A resource can contain JSON too, but only a single text block can stand in for the data.
    pub fn repeats(&self) -> bool {
        self.repeats
    }
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::output::McpContent;
    use serde_json::json;

    use super::{McpOutput, plain};

    #[test]
    fn a_chat_can_read_each_field_of_the_printed_text_even_with_blank_and_multiline_blocks() {
        let content = [
            McpContent::Text { text: String::new() },
            McpContent::Text { text: "North\nPark".into() },
            McpContent::Resource { uri: "map://stop".into(), text: None },
            McpContent::Resource { uri: "map://lines".into(), text: Some("[2, 4]".into()) },
            McpContent::Text { text: " ".into() },
        ];
        let data = json!({"stop": 4});
        let output = McpOutput::new(&content, Some(&data));

        assert_eq!(output.text(), "\nNorth\nPark\nmap://stop\n[2, 4]\n \n{\n  \"stop\": 4\n}");
        assert_eq!(output.text(), plain(&content, Some(&data)));
        assert_eq!(
            output.blocks().collect::<Vec<_>>(),
            [("North\nPark", false), ("map://stop", false), ("[2, 4]", true)]
        );
        assert_eq!(output.structured(), Some("{\n  \"stop\": 4\n}"));
        assert!(!output.repeats());
    }
}
