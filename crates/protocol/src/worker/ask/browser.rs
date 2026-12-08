use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::attachment::MediaType;

/// A call to one of the `browser` server's tools, which the hub answers in the tab of the chat that called, in the
/// session of the workspace the worker is for. Nothing in it names a workspace or a session, so a worker can't reach
/// another workspace's.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UseBrowser {
    pub tool: BrowserTool,
}

/// Each tool with its input, by the name the agent calls it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "name", rename_all = "snake_case")]
pub enum BrowserTool {
    /// The chat's tab as it shows now, as an image of what fits in its window.
    TakeScreenshot,
    /// The workspace's tabs, or with `switch`, has the chat act on that one from now on.
    Tabs {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        switch: Option<BrowserTabId>,
    },
    /// A tool of a newer worker's, which a hub refuses as unsupported.
    #[serde(other)]
    Unknown,
}

/// A tab of the workspace's, as the hub lists it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct BrowserTabId(String);

impl BrowserTabId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Ask for UseBrowser {
    type Answer = BrowserAnswer;

    fn into_ask(self) -> WorkerAsk {
        WorkerAsk::Browser(self)
    }
}

/// What the tool says, which the agent is given as its result. A tool that couldn't do what it's for, as while the
/// hub's browser is off, says why with `failed` set, rather than the ask being refused.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BrowserAnswer {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<PageImage>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub failed: bool,
}

impl BrowserAnswer {
    pub fn said(text: impl Into<String>) -> Self {
        Self { text: text.into(), image: None, failed: false }
    }

    pub fn failed(text: impl Into<String>) -> Self {
        Self { text: text.into(), image: None, failed: true }
    }
}

impl Answer for BrowserAnswer {
    fn read(reply: AskReply) -> Result<Self, AskReply> {
        let AskReply::Browser(answer) = reply else { return Err(reply) };
        Ok(answer)
    }
}

/// An image of a page, such as a screenshot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PageImage {
    pub media_type: MediaType,
    pub data: PageImageBytes,
}

crate::base64_bytes::base64_bytes!(
    /// An image of a page's bytes.
    PageImageBytes
);
