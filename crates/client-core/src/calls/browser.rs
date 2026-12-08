//! A call of the hub's browser, which a chat shows by what it did, as the hub sums it up, such as "Clicked Next page
//! on amazon.com", rather than by its tool's name. Until it answers, and for an answer with no summary, as from an older
//! hub or a CLI that joins a result's texts, it's shown by what its input says it does. Neither ever says an element's
//! number, which means nothing to a person. *Unconfirmed:* the words.

use protocol::capability::calls::output::McpContent;
use protocol::capability::calls::{Call, CallOutput};
use protocol::model::web_site;
use protocol::worker::{BROWSER_SERVER, BrowserToolName};
use serde_json::Value;

use super::recorded::str_field;
use super::{first_line, typed};

/// The most of what's looked for, or of a key's name, that a line holds before it's cut, as the hub cuts a summary's.
const PART_CHARS: usize = 60;
/// The most of a summary a line holds, which the hub keeps shorter, so only a newer hub's could be cut.
const LINE_CHARS: usize = 200;

pub struct Browser<'a> {
    pub tool: BrowserToolName,
    input: &'a Value,
}

impl<'a> Browser<'a> {
    /// `None` for a call of another server, whatever its tool's called, or of a tool the browser doesn't have, which
    /// is shown as any other server's.
    pub fn of(call: &'a Call) -> Option<Self> {
        let Call::Mcp { server, tool, input } = call else { return None };
        let tool = BrowserToolName::named(tool).filter(|_| server.as_str() == BROWSER_SERVER)?;
        Some(Self { tool, input })
    }

    /// What the call did, as the hub summed it up once it answered, or else what its input says it does.
    pub fn line(&self, output: Option<&CallOutput>) -> String {
        output.and_then(summary).map_or_else(|| self.doing(), line)
    }

    /// What its input says it does.
    pub fn doing(&self) -> String {
        let input = |key| str_field(self.input, key);
        match self.tool {
            BrowserToolName::Navigate => {
                input("url").and_then(web_site).map_or_else(|| "Open an address".into(), |site| format!("Open {site}"))
            }
            BrowserToolName::NavigateBack => "Go back".into(),
            BrowserToolName::Snapshot => match input("find").map(part).filter(|find| !find.is_empty()) {
                Some(find) => format!("Look for \"{find}\""),
                None => "List what can be acted on".into(),
            },
            BrowserToolName::Evaluate => "Run JavaScript".into(),
            BrowserToolName::TakeScreenshot => "Take a screenshot".into(),
            BrowserToolName::Tabs if self.input.get("switch").is_some_and(|switch| !switch.is_null()) => {
                "Switch tabs".into()
            }
            BrowserToolName::Tabs => "List the tabs".into(),
            BrowserToolName::Click => "Click".into(),
            BrowserToolName::Type => self.typing(),
            BrowserToolName::FillForm => match self.input.get("fields").and_then(Value::as_array).map(Vec::len) {
                Some(1) => "Fill a field".into(),
                Some(fields) if fields > 1 => format!("Fill {fields} fields"),
                _ => "Fill a form".into(),
            },
            BrowserToolName::PressKey => match input("key").map(part).filter(|key| !key.is_empty()) {
                Some(key) => format!("Press {key}"),
                None => "Press a key".into(),
            },
            BrowserToolName::Scroll => match input("direction") {
                Some(way @ ("up" | "down" | "left" | "right")) => format!("Scroll {way}"),
                _ => "Scroll".into(),
            },
            BrowserToolName::HandleDialog => match self.input.get("accept").and_then(Value::as_bool) {
                Some(true) => "Accept the dialog".into(),
                Some(false) => "Dismiss the dialog".into(),
                None => "Answer the dialog".into(),
            },
        }
    }

    /// What was typed isn't said, since only the hub can tell whether its field is a password's, so only the hub's
    /// summary says it.
    fn typing(&self) -> String {
        let clears = str_field(self.input, "text").is_some_and(str::is_empty);
        let submit = self.input.get("submit").and_then(Value::as_bool) == Some(true);
        match (clears, submit) {
            (true, false) => "Clear a field".into(),
            (true, true) => "Press Enter in a field".into(),
            (false, false) => "Type into a field".into(),
            (false, true) => "Type into a field and press Enter".into(),
        }
    }
}

/// The hub's summary of what the call did. The hub sends it as the first of two texts or more, so one text alone is all
/// a result is, as from an older hub, or a CLI that joins a result's texts.
fn summary(output: &CallOutput) -> Option<&str> {
    summary_at(output).map(|(_, summary)| summary)
}

/// What came back but the summary, as one text, or `None` for a result with no summary.
pub fn without_summary(output: &CallOutput) -> Option<String> {
    let (CallOutput::Mcp { content, structured }, Some((first, _))) = (output, summary_at(output)) else { return None };
    let rest = content.iter().enumerate().filter(|(at, _)| *at != first).map(|(_, content)| content.clone());
    Some(typed::output(&CallOutput::Mcp { content: rest.collect(), structured: structured.clone() }))
}

fn summary_at(output: &CallOutput) -> Option<(usize, &str)> {
    let CallOutput::Mcp { content, .. } = output else { return None };
    let mut texts = content.iter().enumerate().filter_map(|(at, content)| match content {
        McpContent::Text { text } => Some((at, text.as_str())),
        McpContent::Resource { .. } | McpContent::Image { .. } | McpContent::Other { .. } | McpContent::Unknown => None,
    });
    let first = texts.next()?;
    texts.next().map(|_| first)
}

fn line(summary: &str) -> String {
    cut(first_line(summary), LINE_CHARS)
}

fn part(text: &str) -> String {
    cut(first_line(text), PART_CHARS)
}

fn cut(text: &str, most: usize) -> String {
    let mut chars = text.chars();
    let kept: String = chars.by_ref().take(most).collect();
    if chars.next().is_some() { format!("{kept}…") } else { kept }
}

#[cfg(test)]
mod tests {
    use protocol::attachment::{Attachment, MediaType};
    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::model::AttachmentId;
    use protocol::worker::BrowserToolName;
    use serde_json::{Value, json};

    use super::super::{Recorded, ToolCall};
    use super::{Browser, summary, without_summary};

    fn browser(server: &str, tool: &str, input: Value) -> Call {
        Call::Mcp { server: server.into(), tool: tool.into(), input }
    }

    fn doing(tool: &str, input: Value) -> String {
        let call = browser("browser", tool, input);
        let ToolCall::Browser(browser) = ToolCall::read(Recorded::Typed(&call)) else {
            panic!("{tool} isn't the browser's")
        };
        assert_eq!(Recorded::Typed(&call).summary(), Some(browser.doing()), "the same wherever it's shown");
        browser.line(None)
    }

    fn texts(texts: &[&str]) -> CallOutput {
        let content = texts.iter().map(|text| McpContent::Text { text: (*text).to_string() }).collect();
        CallOutput::Mcp { content, structured: None }
    }

    /// Each tool once, and again with any input that changes what it does, by what the input says alone.
    #[test]
    fn a_call_that_hasnt_answered_says_what_it_does_from_its_input_with_no_elements_number_or_typed_text() {
        let said = [
            doing("navigate", json!({ "url": "https://www.amazon.com/s?k=cable" })),
            doing("navigate", json!({ "url": "file:///etc/hosts" })),
            doing("navigate_back", json!({})),
            doing("snapshot", json!({})),
            doing("snapshot", json!({ "find": "add to cart" })),
            doing("evaluate", json!({ "function": "() => document.title" })),
            doing("take_screenshot", json!({})),
            doing("tabs", json!({})),
            doing("tabs", json!({ "switch": "T2" })),
            doing("click", json!({ "element": 12 })),
            doing("type", json!({ "element": 12, "text": "usb c cable" })),
            doing("type", json!({ "element": 12, "text": "usb c cable", "submit": true })),
            doing("type", json!({ "element": 12, "text": "" })),
            doing(
                "fill_form",
                json!({ "fields": [{ "element": 4, "value": "Ada" }, { "element": 5, "value": true }] }),
            ),
            doing("fill_form", json!({ "fields": [{ "element": 4, "value": "Ada" }] })),
            doing("press_key", json!({ "key": "Enter" })),
            doing("scroll", json!({ "direction": "down" })),
            doing("handle_dialog", json!({ "accept": true })),
            doing("handle_dialog", json!({ "accept": false })),
        ];

        assert_eq!(
            said,
            [
                "Open amazon.com",
                "Open an address",
                "Go back",
                "List what can be acted on",
                "Look for \"add to cart\"",
                "Run JavaScript",
                "Take a screenshot",
                "List the tabs",
                "Switch tabs",
                "Click",
                "Type into a field",
                "Type into a field and press Enter",
                "Clear a field",
                "Fill 2 fields",
                "Fill a field",
                "Press Enter",
                "Scroll down",
                "Accept the dialog",
                "Dismiss the dialog",
            ]
        );
        assert!(said.iter().all(|said| !said.contains("12") && !said.contains('4')), "{said:?}");
        assert!(said.iter().all(|said| !said.contains("usb")), "what was typed may be a password: {said:?}");
    }

    #[test]
    fn input_it_cant_read_still_says_which_tool_and_a_long_text_is_cut() {
        let long = "word ".repeat(40);

        let said = [
            doing("navigate", json!({ "url": 7 })),
            doing("fill_form", json!({})),
            doing("press_key", json!({})),
            doing("scroll", json!({ "direction": "sideways" })),
            doing("handle_dialog", json!({})),
            doing("press_key", json!({ "key": long })),
        ];

        assert_eq!(&said[..5], ["Open an address", "Fill a form", "Press a key", "Scroll", "Answer the dialog"]);
        assert_eq!(said[5], format!("Press {}…", "word ".repeat(12)));
    }

    /// Every tool's line once it answered is the hub's summary, whichever tool it was and whether it failed.
    #[test]
    fn a_call_that_answered_says_what_the_hub_summed_it_up_as() {
        let image = McpContent::Image {
            image: Attachment {
                id: AttachmentId::from("shot"),
                name: "shot.png".into(),
                media_type: MediaType::Png,
                size_bytes: 3,
            },
        };
        let mut shot = texts(&["Took a screenshot of example.com", "The chat's tab as it shows now."]);
        if let CallOutput::Mcp { content, .. } = &mut shot {
            content.push(image);
        }
        let call = browser("browser", "take_screenshot", json!({}));
        let screenshot = Browser::of(&call).unwrap();

        for tool in BrowserToolName::ALL {
            let call = browser("browser", tool.name(), json!({}));
            let output = texts(&["Did it on example.com", "What it said."]);
            assert_eq!(Browser::of(&call).unwrap().line(Some(&output)), "Did it on example.com", "{tool:?}");
        }
        assert_eq!(screenshot.line(Some(&shot)), "Took a screenshot of example.com");
        assert_eq!(summary(&shot), Some("Took a screenshot of example.com"));
        assert_eq!(without_summary(&shot).as_deref(), Some("The chat's tab as it shows now."), "the image isn't text");
        let failed = texts(&["Couldn't click Next page", "Element 3 is under a cookie banner."]);
        assert_eq!(without_summary(&failed).as_deref(), Some("Element 3 is under a cookie banner."));
    }

    /// One text is all an older hub's answer is, and all a CLI that joins a result's texts gives, so it's never taken
    /// for a summary.
    #[test]
    fn an_answer_with_no_summary_says_what_the_input_does() {
        let call = browser("browser", "take_screenshot", json!({}));
        let screenshot = Browser::of(&call).unwrap();

        let said = [
            screenshot.line(Some(&texts(&["The chat's tab as it shows now."]))),
            screenshot.line(Some(&CallOutput::Words { text: "Couldn't: the browser is off.".into() })),
            screenshot.line(Some(&texts(&[]))),
        ];

        assert_eq!(said, ["Take a screenshot"; 3]);
        assert_eq!((summary(&texts(&["One text"])), without_summary(&texts(&["One text"]))), (None, None));
    }

    #[test]
    fn another_servers_tool_of_the_same_name_and_a_tool_the_browser_doesnt_have_are_shown_as_any_other() {
        let others = [
            browser("playwright", "click", json!({ "element": 1 })),
            browser("browser_mcp", "navigate", json!({ "url": "https://example.com/" })),
            browser("browser", "drag", json!({})),
            Call::Other { tool: "navigate".into(), input: json!({}) },
        ];

        for call in &others {
            assert!(Browser::of(call).is_none(), "{call:?}");
            assert!(matches!(ToolCall::read(Recorded::Typed(call)), ToolCall::Other(_)), "{call:?}");
        }
    }
}
