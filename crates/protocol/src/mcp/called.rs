use serde_json::{Value, json};

use crate::worker::PageImage;

/// What a tool said, which the agent is given as its result in either version.
pub struct Called {
    /// What the call did, in a sentence, which a client shows as the call's line. Given as the first text, before
    /// `text`, in either version, since texts are all a CLI carries back, and the agent's adapter takes it from there.
    pub summary: Option<String>,
    pub text: String,
    pub structured: Option<Value>,
    /// Given after the text, as both versions give an image.
    pub image: Option<PageImage>,
    /// The tool couldn't do what it's for, which the agent reads as its result rather than as MCP failing.
    pub is_error: bool,
}

impl Called {
    /// Clients can pass either representation to their model. Both carry the complete answer.
    pub fn record(value: Value) -> Self {
        Self { summary: None, text: value.to_string(), structured: Some(value), image: None, is_error: false }
    }

    pub fn error(code: &str, message: impl AsRef<str>) -> Self {
        Self::failed(json!({"code":code,"message":message.as_ref()}).to_string())
    }

    pub fn failed(text: String) -> Self {
        Self { summary: None, text, structured: None, image: None, is_error: true }
    }

    pub fn to_json(&self) -> Value {
        self.result(false)
    }

    pub fn result(&self, legacy: bool) -> Value {
        let mut result = json!({ "content": self.content(), "isError": self.is_error });
        if !legacy {
            result["resultType"] = json!("complete");
        }
        if let Some(value) = &self.structured {
            result["structuredContent"] = value.clone();
        }
        result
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
