use browser::{Direction, ElementNumber, Key};
use protocol::worker::{BrowserAnswer, BrowserElement, BrowserTabId, BrowserTool, ScrollDirection};

use super::addresses::Openable;
use super::summaries::Deed;
use super::words;

/// The browser's tools, by what each does, as [`protocol::worker::BrowserTool`] names them.
pub(crate) enum BrowserCall {
    TakeScreenshot,
    Tabs {
        switch: Option<BrowserTabId>,
    },
    Navigate {
        to: Openable,
    },
    NavigateBack,
    Snapshot {
        find: Option<String>,
    },
    Evaluate {
        function: String,
    },
    Click {
        element: ElementNumber,
    },
    Type {
        element: ElementNumber,
        text: String,
        submit: bool,
    },
    FillForm {
        fields: Vec<(ElementNumber, String)>,
    },
    /// With the key as the agent named it, as a person reads it.
    PressKey {
        key: Key,
        given: String,
    },
    Scroll {
        direction: Direction,
    },
    HandleDialog {
        accept: bool,
        prompt_text: Option<String>,
    },
}

/// Why a tool's call isn't one to make.
pub(crate) enum NotACall {
    /// A newer worker's tool, which the hub refuses as unsupported.
    Unknown,
    /// Input the browser would never be given, as an address it doesn't open, answered without Chrome being asked
    /// anything, or even started, with its summary.
    Answered(BrowserAnswer),
}

impl BrowserCall {
    pub(crate) fn of(tool: BrowserTool) -> Result<Self, NotACall> {
        let number = |element: BrowserElement| ElementNumber(element.number());
        Ok(match tool {
            BrowserTool::TakeScreenshot => Self::TakeScreenshot,
            BrowserTool::Tabs { switch } => Self::Tabs { switch },
            BrowserTool::Navigate { url } => match Openable::parse(&url) {
                Ok(to) => Self::Navigate { to },
                Err(why) => {
                    let refused = BrowserAnswer::failed(words::not_opened(&url, &why));
                    let summary = Some(Deed::opening(&url).couldnt());
                    return Err(NotACall::Answered(BrowserAnswer { summary, ..refused }));
                }
            },
            BrowserTool::NavigateBack => Self::NavigateBack,
            BrowserTool::Snapshot { find } => Self::Snapshot { find },
            BrowserTool::Evaluate { function } => Self::Evaluate { function },
            BrowserTool::Click { element } => Self::Click { element: number(element) },
            BrowserTool::Type { element, text, submit } => Self::Type { element: number(element), text, submit },
            BrowserTool::FillForm { fields } => Self::FillForm {
                fields: fields.into_iter().map(|field| (number(field.element), field.value)).collect(),
            },
            BrowserTool::PressKey { key: given } => {
                let Ok(key) = Key::parse(&given) else {
                    let refused = BrowserAnswer::failed(words::unknown_key(&given));
                    let summary = Some(Deed::pressing(&given).couldnt());
                    return Err(NotACall::Answered(BrowserAnswer { summary, ..refused }));
                };
                Self::PressKey { key, given }
            }
            BrowserTool::Scroll { direction } => Self::Scroll {
                direction: match direction {
                    ScrollDirection::Up => Direction::Up,
                    ScrollDirection::Down => Direction::Down,
                    ScrollDirection::Left => Direction::Left,
                    ScrollDirection::Right => Direction::Right,
                },
            },
            BrowserTool::HandleDialog { accept, prompt_text } => Self::HandleDialog { accept, prompt_text },
            BrowserTool::Unknown => return Err(NotACall::Unknown),
        })
    }

    /// What the call does, as "Couldn't …" says it.
    pub(super) fn doing(&self) -> &'static str {
        match self {
            Self::TakeScreenshot => "take a screenshot",
            Self::Tabs { switch: None } => "list the tabs",
            Self::Tabs { switch: Some(_) } => "switch tabs",
            Self::Navigate { .. } => "open the page",
            Self::NavigateBack => "go back",
            Self::Snapshot { .. } => "list the page's elements",
            Self::Evaluate { .. } => "run the function",
            Self::Click { .. } => "click",
            Self::Type { .. } => "type",
            Self::FillForm { .. } => "fill the form",
            Self::PressKey { .. } => "press the key",
            Self::Scroll { .. } => "scroll",
            Self::HandleDialog { .. } => "answer the dialog",
        }
    }
}
