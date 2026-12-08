use protocol::worker::PageImage;
use serde_json::{Value, json};

/// What a tool said, which the agent is given as its result in either version.
pub(in super::super) struct Called {
    /// What the call did, in a sentence, which a client shows as the call's line. Given as the first text, before
    /// `text`, so a client finds it there in either version, and one that doesn't know it reads it as part of the
    /// result.
    pub(in super::super) summary: Option<String>,
    pub(in super::super) text: String,
    /// Given after the text, as both versions give an image.
    pub(in super::super) image: Option<PageImage>,
    /// The tool couldn't do what it's for, which the agent reads as its result rather than as MCP failing.
    pub(in super::super) is_error: bool,
}

impl Called {
    pub(in super::super) fn text(text: String) -> Self {
        Self { summary: None, text, image: None, is_error: false }
    }

    pub(in super::super) fn failed(text: String) -> Self {
        Self { summary: None, text, image: None, is_error: true }
    }

    pub(in super::super) fn to_json(&self) -> Value {
        json!({ "resultType": "complete", "content": self.content(), "isError": self.is_error })
    }

    /// As MCP 2025-06-18 has it, without the result's type.
    pub(super) fn legacy(&self) -> Value {
        json!({ "content": self.content(), "isError": self.is_error })
    }

    fn content(&self) -> Vec<Value> {
        let summary = self.summary.iter().map(|summary| json!({ "type": "text", "text": summary }));
        let mut content: Vec<Value> = summary.chain([json!({ "type": "text", "text": self.text })]).collect();
        if let Some(PageImage { media_type, data }) = &self.image {
            content.push(json!({ "type": "image", "data": data, "mimeType": media_type.mime() }));
        }
        content
    }
}
