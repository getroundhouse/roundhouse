//! A call of the hub's browser, which a chat shows by what it did, as the hub sums it up, such as "Clicked Next page
//! on amazon.com", rather than by its tool's name. Until it answers, and for an answer with no summary, as from an
//! older hub or a CLI that joins a result's texts, it's shown by what its input says it does. Neither ever says an
//! element's number, which means nothing to a person. *Unconfirmed:* the words.

use protocol::capability::calls::{Call, CallOutput};
use protocol::model::web_site;
use protocol::short_text::first_line;
use protocol::worker::{BROWSER_SERVER, BrowserAnswer, BrowserToolName};
use serde_json::Value;

use super::recorded::str_field;

/// The most of a summary a line holds. A hub's is shorter, but for one that names a site with a very long name, since
/// the hub cuts only the parts of it [`BrowserAnswer::PART_CHARS`] limits.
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
            BrowserToolName::Snapshot => match input("find").and_then(part) {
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
            BrowserToolName::PressKey => match input("key").and_then(part) {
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

fn summary(output: &CallOutput) -> Option<&str> {
    let CallOutput::Mcp { summary, .. } = output else { return None };
    summary.as_deref()
}

fn line(summary: &str) -> String {
    first_line(summary, LINE_CHARS).unwrap_or_default()
}

/// What's looked for, or a key's name, cut as the hub cuts a summary's.
fn part(text: &str) -> Option<String> {
    first_line(text, BrowserAnswer::PART_CHARS)
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::worker::BrowserToolName;
    use serde_json::{Value, json};

    use super::super::{Recorded, ToolCall};
    use super::Browser;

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

    fn answered(summary: Option<&str>, texts: &[&str]) -> CallOutput {
        let content = texts.iter().map(|text| McpContent::Text { text: (*text).to_string() }).collect();
        CallOutput::Mcp { content, summary: summary.map(Into::into), structured: None }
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
        assert_eq!(said[5], format!("Press {}…", "word ".repeat(12).trim_end()));
    }

    /// Every tool's line once it answered is the hub's summary, whichever tool it was.
    #[test]
    fn a_call_that_answered_says_what_the_hub_summed_it_up_as() {
        let output = answered(Some("Did it on example.com"), &["What it said."]);

        for tool in BrowserToolName::ALL {
            let call = browser("browser", tool.name(), json!({}));
            assert_eq!(Browser::of(&call).unwrap().line(Some(&output)), "Did it on example.com", "{tool:?}");
        }
    }

    /// An older hub's answer has none, and so has one through a CLI that joins a result's texts.
    #[test]
    fn an_answer_with_no_summary_says_what_the_input_does() {
        let call = browser("browser", "take_screenshot", json!({}));
        let screenshot = Browser::of(&call).unwrap();

        let said = [
            screenshot.line(Some(&answered(None, &["The chat's tab as it shows now."]))),
            screenshot.line(Some(&CallOutput::Words { text: "Couldn't: the browser is off.".into() })),
            screenshot.line(Some(&answered(None, &[]))),
        ];

        assert_eq!(said, ["Take a screenshot"; 3]);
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
