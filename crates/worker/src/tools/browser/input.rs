//! A call's input, read into the ask, or why it can't be.

use protocol::worker::{BrowserElement, BrowserTabId, BrowserTool, FormField, ScrollDirection};
use serde_json::{Map, Value};

use super::acting::{CLICK, FILL_FORM, HANDLE_DIALOG, PRESS_KEY, SCROLL, TYPE};
use super::going::{EVALUATE, NAVIGATE, NAVIGATE_BACK, SNAPSHOT, TABS, TAKE_SCREENSHOT};

pub(super) enum Unread {
    Unknown,
    Failed(&'static str),
}

/// What the call was given, with nothing given as `null` counted as given.
struct Input<'a>(Option<&'a Map<String, Value>>);

impl Input<'_> {
    fn given(&self, name: &str) -> Option<&Value> {
        self.0.and_then(|input| input.get(name)).filter(|value| !value.is_null())
    }

    fn text(&self, name: &str, why: &'static str) -> Result<Option<String>, Unread> {
        match self.given(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(Unread::Failed(why)),
        }
    }

    fn needed(&self, name: &str, why: &'static str, missing: &'static str) -> Result<String, Unread> {
        self.text(name, why)?.ok_or(Unread::Failed(missing))
    }

    fn element(&self) -> Result<BrowserElement, Unread> {
        let given = self.given("element").ok_or(Unread::Failed("Give `element`, a number `snapshot` gave."))?;
        element_of(given)
    }
}

/// An element's number, which a model sometimes gives as text.
fn element_of(given: &Value) -> Result<BrowserElement, Unread> {
    let number = given.as_u64().or_else(|| given.as_str().and_then(|text| text.trim().parse().ok()));
    let number = number.and_then(|number| u32::try_from(number).ok()).filter(|number| *number > 0);
    number.map(BrowserElement::new).ok_or(Unread::Failed("`element` is a number `snapshot` gave."))
}

pub(super) fn tool_of(params: &Map<String, Value>) -> Result<BrowserTool, Unread> {
    let input = Input(params.get("arguments").and_then(Value::as_object));
    Ok(match params.get("name").and_then(Value::as_str) {
        Some(NAVIGATE) => BrowserTool::Navigate {
            url: input.needed(
                "url",
                "`url` is the address to open, as text.",
                "Give `url`, the `http` or `https` address to open.",
            )?,
        },
        Some(NAVIGATE_BACK) => BrowserTool::NavigateBack,
        Some(SNAPSHOT) => BrowserTool::Snapshot { find: input.text("find", "`find` is words, as text.")? },
        Some(EVALUATE) => BrowserTool::Evaluate {
            function: input.needed(
                "function",
                "`function` is the function's source, as text.",
                "Give `function`, the source to run.",
            )?,
        },
        Some(TAKE_SCREENSHOT) => BrowserTool::TakeScreenshot,
        Some(TABS) => {
            let switch = input.text("switch", "`switch` is a tab's ID, as they're listed.")?;
            BrowserTool::Tabs { switch: switch.map(|to| BrowserTabId::new(to.as_str())) }
        }
        Some(CLICK) => BrowserTool::Click { element: input.element()? },
        Some(TYPE) => BrowserTool::Type {
            element: input.element()?,
            text: input.needed("text", "`text` is what to type, as text.", "Give `text`, what to type.")?,
            submit: input
                .given("submit")
                .map_or(Ok(false), |submit| submit.as_bool().ok_or(Unread::Failed("`submit` is `true` or `false`.")))?,
        },
        Some(FILL_FORM) => BrowserTool::FillForm { fields: fields_of(input.given("fields"))? },
        Some(PRESS_KEY) => BrowserTool::PressKey {
            key: input.needed("key", "`key` is a key's name, as text.", "Give `key`, the key to press.")?,
        },
        Some(SCROLL) => BrowserTool::Scroll { direction: direction_of(input.given("direction"))? },
        Some(HANDLE_DIALOG) => BrowserTool::HandleDialog {
            accept: input
                .given("accept")
                .and_then(Value::as_bool)
                .ok_or(Unread::Failed("Give `accept`, `true` for OK or `false` for Cancel."))?,
            prompt_text: input.text("promptText", "`promptText` is what to type into a prompt, as text.")?,
        },
        _ => return Err(Unread::Unknown),
    })
}

/// `fill_form`'s fields, each an element and its value, which a box's may be given as `true` or `false` rather than
/// as text.
fn fields_of(given: Option<&Value>) -> Result<Vec<FormField>, Unread> {
    const FIELDS: &str = "Give `fields`, a list of each field's `element` and `value`.";
    let given = given.and_then(Value::as_array).filter(|fields| !fields.is_empty()).ok_or(Unread::Failed(FIELDS))?;
    given
        .iter()
        .map(|field| {
            let value = field.get("value").and_then(|value| {
                value.as_str().map(str::to_string).or_else(|| value.as_bool().map(|ticked| ticked.to_string()))
            });
            let value = value.ok_or(Unread::Failed("Each field's `value` is text, or `true` or `false`."))?;
            Ok(FormField { element: element_of(field.get("element").ok_or(Unread::Failed(FIELDS))?)?, value })
        })
        .collect()
}

fn direction_of(given: Option<&Value>) -> Result<ScrollDirection, Unread> {
    Ok(match given.and_then(Value::as_str) {
        Some("up") => ScrollDirection::Up,
        Some("down") => ScrollDirection::Down,
        Some("left") => ScrollDirection::Left,
        Some("right") => ScrollDirection::Right,
        _ => return Err(Unread::Failed("Give `direction`: `up`, `down`, `left` or `right`.")),
    })
}

/// Whether the call changes something, so has a [`protocol::worker::UseBrowser::key`]. One that reads is done again if
/// it's asked again, which answers with what the page shows then.
pub(super) fn changes(tool: &BrowserTool) -> bool {
    match tool {
        BrowserTool::Navigate { .. }
        | BrowserTool::NavigateBack
        | BrowserTool::Evaluate { .. }
        | BrowserTool::Tabs { switch: Some(_) }
        | BrowserTool::Click { .. }
        | BrowserTool::Type { .. }
        | BrowserTool::FillForm { .. }
        | BrowserTool::PressKey { .. }
        | BrowserTool::Scroll { .. }
        | BrowserTool::HandleDialog { .. } => true,
        BrowserTool::Snapshot { .. }
        | BrowserTool::TakeScreenshot
        | BrowserTool::Tabs { switch: None }
        | BrowserTool::Unknown => false,
    }
}
