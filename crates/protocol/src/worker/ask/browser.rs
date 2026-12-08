use serde::{Deserialize, Serialize};

use super::{Answer, Ask, AskReply, WorkerAsk};
use crate::attachment::MediaType;
use crate::model::AskKey;

/// A call to one of the `browser` server's tools, which the hub answers in the tab of the chat that called, in the
/// session of the workspace the worker is for. Nothing in it names a workspace or a session, so a worker can't reach
/// another workspace's. A call that changes something carries a `key`, and asked again with it, the hub answers with
/// what the first did rather than doing it again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct UseBrowser {
    pub tool: BrowserTool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<AskKey>,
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
    /// Opens an address in the chat's tab, which has to be `http` or `https`.
    Navigate { url: String },
    /// Goes back a page in the chat's tab.
    NavigateBack,
    /// The elements of the chat's tab a person can act on, numbered, or only those whose role or name holds `find`.
    Snapshot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        find: Option<String>,
    },
    /// Runs a JavaScript function in the chat's tab's page, and returns its value.
    Evaluate { function: String },
    /// Clicks an element of the chat's tab's page.
    Click { element: BrowserElement },
    /// Types `text` in place of what a field holds, and with `submit` presses Enter after.
    Type {
        element: BrowserElement,
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        submit: bool,
    },
    /// Fills each field with its value, in turn.
    FillForm { fields: Vec<FormField> },
    /// Presses a key where the page's focus is, by Playwright's name for it, such as `Enter` or `Control+a`.
    PressKey { key: String },
    /// Scrolls about a window.
    Scroll { direction: ScrollDirection },
    /// Accepts or dismisses the dialog the page has open, with `prompt_text` in a prompt's field.
    HandleDialog {
        accept: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt_text: Option<String>,
    },
    /// A tool of a newer worker's, which a hub refuses as unsupported.
    #[serde(other)]
    Unknown,
}

impl BrowserTool {
    /// Which of the tools this is a call of, or `None` for one of a newer worker's.
    pub fn tool(&self) -> Option<BrowserToolName> {
        Some(match self {
            Self::TakeScreenshot => BrowserToolName::TakeScreenshot,
            Self::Tabs { .. } => BrowserToolName::Tabs,
            Self::Navigate { .. } => BrowserToolName::Navigate,
            Self::NavigateBack => BrowserToolName::NavigateBack,
            Self::Snapshot { .. } => BrowserToolName::Snapshot,
            Self::Evaluate { .. } => BrowserToolName::Evaluate,
            Self::Click { .. } => BrowserToolName::Click,
            Self::Type { .. } => BrowserToolName::Type,
            Self::FillForm { .. } => BrowserToolName::FillForm,
            Self::PressKey { .. } => BrowserToolName::PressKey,
            Self::Scroll { .. } => BrowserToolName::Scroll,
            Self::HandleDialog { .. } => BrowserToolName::HandleDialog,
            Self::Unknown => return None,
        })
    }
}

/// Each of the tools, by the name an agent calls it, which [`BrowserTool`] holds the input of. A client tells a call of
/// one by it, so a tool a newer worker serves is one it doesn't know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserToolName {
    Navigate,
    NavigateBack,
    Snapshot,
    Evaluate,
    TakeScreenshot,
    Tabs,
    Click,
    Type,
    FillForm,
    PressKey,
    Scroll,
    HandleDialog,
}

impl BrowserToolName {
    /// In the order the server lists them.
    pub const ALL: [Self; 12] = [
        Self::Navigate,
        Self::NavigateBack,
        Self::Snapshot,
        Self::Evaluate,
        Self::TakeScreenshot,
        Self::Tabs,
        Self::Click,
        Self::Type,
        Self::FillForm,
        Self::PressKey,
        Self::Scroll,
        Self::HandleDialog,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Navigate => "navigate",
            Self::NavigateBack => "navigate_back",
            Self::Snapshot => "snapshot",
            Self::Evaluate => "evaluate",
            Self::TakeScreenshot => "take_screenshot",
            Self::Tabs => "tabs",
            Self::Click => "click",
            Self::Type => "type",
            Self::FillForm => "fill_form",
            Self::PressKey => "press_key",
            Self::Scroll => "scroll",
            Self::HandleDialog => "handle_dialog",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }
}

/// An element of a page, by the number `snapshot` gave it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(transparent)]
pub struct BrowserElement(u32);

impl BrowserElement {
    pub fn new(number: u32) -> Self {
        Self(number)
    }

    pub fn number(self) -> u32 {
        self.0
    }
}

/// A field of a form, and what to fill it with: text, `true` or `false` for a box or a radio button, or a list's
/// option.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FormField {
    pub element: BrowserElement,
    pub value: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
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
    /// What the call did, in one short sentence a chat shows as the call's line, such as "Clicked Next page on
    /// amazon.com". Only the hub knows what a call acted on, since its input has only an element's number. The worker
    /// gives it to the agent as the result's first text, before `text`. `None` from an older hub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

impl BrowserAnswer {
    pub fn said(text: impl Into<String>) -> Self {
        Self { text: text.into(), image: None, failed: false, summary: None }
    }

    pub fn failed(text: impl Into<String>) -> Self {
        Self { text: text.into(), image: None, failed: true, summary: None }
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
