use serde_json::Value;

use super::{description, first_line, main_input};

/// More than a line has room for, so a huge input isn't copied to be cut off.
const DETAIL_CHARS: usize = 200;

pub(super) const UNKNOWN_TOOL: &str = "Unknown tool";

pub struct Other {
    pub title: String,
    /// `None` where the title is already the tool's name.
    pub tool: Option<String>,
    pub detail: Option<String>,
    /// Prefers what the agent said it's for to whichever input comes first, which says less.
    pub(super) summary: Option<String>,
}

impl Other {
    pub fn name(&self) -> &str {
        self.tool.as_deref().unwrap_or(&self.title)
    }

    pub(super) fn typed(tool: &str, input: &Value) -> Self {
        Self::named(tool_name(tool), input)
    }

    fn named(tool: String, input: &Value) -> Self {
        let described = description(input);
        let (title, tool) = match described {
            Some(description) => (description.to_string(), Some(tool)),
            None => (tool, None),
        };
        let usual = main_input(input).map(line);
        let detail = usual.clone().or_else(|| first_input(input));
        let summary = usual.or_else(|| described.map(str::to_string)).or_else(|| detail.clone());
        Self { title, tool, detail, summary }
    }
}

pub(crate) fn tool_name(tool: &str) -> String {
    Some(readable(tool)).filter(|tool| !tool.is_empty()).unwrap_or_else(|| UNKNOWN_TOOL.to_string())
}

fn readable(name: &str) -> String {
    let words: Vec<String> = name.split(['_', '-', ' ', '.']).flat_map(split_case).collect();
    let mut out = String::new();
    for (i, word) in words.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let shouting = word.chars().filter(|c| c.is_alphabetic()).count() > 1 && !word.chars().any(char::is_lowercase);
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            if shouting {
                out.push_str(word);
            } else if i == 0 {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            } else {
                out.extend(first.to_lowercase());
                out.push_str(chars.as_str());
            }
        }
    }
    out
}

/// Splits `getWorkspaceDiff` into `get`, `Workspace` and `Diff`, and `HTTPServer` into `HTTP` and `Server`.
fn split_case(part: &str) -> Vec<String> {
    let chars: Vec<char> = part.chars().collect();
    let mut words = Vec::new();
    let mut word = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let after_lower = i > 0 && (chars[i - 1].is_lowercase() || chars[i - 1].is_ascii_digit());
        let ends_capitals = i > 0 && chars[i - 1].is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        if c.is_uppercase() && (after_lower || ends_capitals) && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        word.push(c);
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

fn line(text: &str) -> String {
    first_line(text).chars().take(DETAIL_CHARS).collect()
}

fn first_input(input: &Value) -> Option<String> {
    let (key, value) = input.as_object()?.iter().find(|(key, _)| *key != "description")?;
    let value = match value.as_str() {
        Some(text) => format!("\"{}\"", line(text)),
        None => line(&value.to_string()),
    };
    Some(format!("{key}: {value}"))
}

#[cfg(test)]
mod tests {
    use protocol::capability::calls::Call;
    use protocol::capability::setup::ServerName;
    use serde_json::{Value, json};

    use super::{Other, readable};
    use crate::calls::{Recorded, ToolCall};

    fn read(tool: &str, input: Value) -> Other {
        let call = Call::Other { tool: tool.to_string(), input };
        let ToolCall::Other(other) = ToolCall::read(Recorded::Typed(&call)) else { panic!("read as another kind") };
        other
    }

    #[spec_link::spec("chats/tool-calls/other-tools.md", "on-its-line")]
    #[test]
    fn a_tool_s_input_that_matters_most_is_its_detail() {
        assert_eq!(read("list", json!({ "labels": ["bug"] })).detail.as_deref(), Some("labels: [\"bug\"]"));
    }

    #[spec_link::spec("chats/tool-calls/other-tools.md", "on-its-line")]
    #[test]
    fn names_are_made_readable_whatever_their_case() {
        assert_eq!(readable("GetWorkspaceDiff"), "Get workspace diff");
        assert_eq!(readable("get_workspace_diff"), "Get workspace diff");
        assert_eq!(readable("list-open-PR"), "List open PR");
        assert_eq!(readable("HTTPServer"), "HTTP server");
        assert_eq!(readable("WebFetch"), "Web fetch");
    }

    #[spec_link::spec("chats/tool-calls/other-tools.md", "on-its-line")]
    #[test]
    fn the_agent_s_description_comes_first_with_the_tool_after_it() {
        let other = read("NotebookEdit", json!({ "description": "Fix the plot", "notebook_path": "a.ipynb" }));

        assert_eq!(other.title, "Fix the plot");
        assert_eq!(other.tool.as_deref(), Some("Notebook edit"));
        assert_eq!(other.detail.as_deref(), Some("notebook_path: \"a.ipynb\""));
    }

    #[spec_link::spec("chats/tool-calls/other-tools.md", "on-its-line")]
    #[test]
    fn the_usual_input_is_shown_on_its_own() {
        let other = read("ToolSearch", json!({ "max_results": 2, "query": "select:Read\nmore" }));

        assert_eq!(other.detail.as_deref(), Some("select:Read"));
        assert_eq!(read("Ping", json!({})).detail, None);
    }

    #[spec_link::spec("chats/tool-calls/other-tools.md", "on-its-line")]
    #[test]
    fn a_typed_tool_with_no_kind_is_read_as_any_other() {
        let read = |call: &Call| {
            let ToolCall::Other(other) = ToolCall::read(Recorded::Typed(call)) else { panic!("read as another kind") };
            other
        };
        let input = json!({ "title": "Signals" });

        let server = |call| Recorded::Typed(call).server().map(ServerName::as_str);
        let from_github = Call::Mcp { server: "github".into(), tool: "create_issue".into(), input };
        let mcp = read(&from_github);
        let named = (mcp.title.as_str(), server(&from_github), mcp.detail.as_deref());
        assert_eq!(named, ("Create issue", Some("github"), Some("title: \"Signals\"")));
        let from_none = Call::Other { tool: "list_open_PR".into(), input: json!({ "query": "signals" }) };
        let other = read(&from_none);
        assert_eq!(
            (other.title.as_str(), server(&from_none), other.summary.as_deref()),
            ("List open PR", None, Some("signals"))
        );
        assert_eq!(read(&Call::Other { tool: " ".into(), input: json!({}) }).title, "Unknown tool");
    }
}
