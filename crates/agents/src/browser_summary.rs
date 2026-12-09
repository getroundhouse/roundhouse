//! The hub's browser says what each call did, such as "Clicked Next page on shop.example", which the worker sends as
//! the first of the result's texts, since texts are all a CLI carries back to its agent.

use protocol::capability::calls::output::McpContent;
use protocol::capability::calls::{Call, CallOutput};
use protocol::worker::{BROWSER_SERVER, BrowserToolName};

/// Takes the first of two texts or more of a result of one of [`BROWSER_SERVER`]'s tools as its summary. One text
/// alone is a call the worker refused, or what a CLI that joins a result's texts gives, so it has none. A server by
/// another name, or a tool the browser doesn't have, is left alone, whatever its tools are called.
pub(crate) fn lifted(call: &Call, mut output: CallOutput) -> CallOutput {
    if let Call::Mcp { server, tool, .. } = call
        && server.as_str() == BROWSER_SERVER
        && BrowserToolName::named(tool).is_some()
        && let CallOutput::Mcp { content, summary, .. } = &mut output
    {
        let mut texts = content.iter_mut().enumerate().filter_map(|(at, block)| match block {
            McpContent::Text { text } => Some((at, text)),
            McpContent::Image { .. } | McpContent::Resource { .. } | McpContent::Other { .. } | McpContent::Unknown => {
                None
            }
        });
        if let (Some((at, first)), Some(_)) = (texts.next(), texts.next()) {
            *summary = Some(std::mem::take(first));
            content.remove(at);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use protocol::attachment::{Attachment, MediaType};
    use protocol::capability::calls::output::McpContent;
    use protocol::capability::calls::{Call, CallOutput};
    use protocol::model::AttachmentId;
    use serde_json::json;

    fn lifted(server: &str, tool: &str, content: Vec<McpContent>) -> CallOutput {
        let call = Call::Mcp { server: server.into(), tool: tool.into(), input: json!({}) };
        super::lifted(&call, CallOutput::Mcp { content, summary: None, structured: None })
    }

    fn text(text: &str) -> McpContent {
        McpContent::Text { text: text.into() }
    }

    fn mcp(summary: Option<&str>, content: Vec<McpContent>) -> CallOutput {
        CallOutput::Mcp { content, summary: summary.map(Into::into), structured: None }
    }

    /// Whether the call failed isn't said apart, since the hub sums up a call that failed as one that didn't.
    #[test]
    fn the_first_of_two_texts_or_more_is_the_summary_and_an_image_isnt_text() {
        let image = McpContent::Image {
            image: Attachment {
                id: AttachmentId::from("shot"),
                name: "shot.png".into(),
                media_type: MediaType::Png,
                size_bytes: 3,
            },
        };

        let shot = lifted(
            "browser",
            "take_screenshot",
            vec![image.clone(), text("Took a screenshot of example.com"), text("The chat's tab as it shows now.")],
        );
        let failed = lifted("browser", "click", vec![text("Couldn't click Next page"), text("It's covered.")]);

        let rest = vec![image, text("The chat's tab as it shows now.")];
        assert_eq!(shot, mcp(Some("Took a screenshot of example.com"), rest));
        assert_eq!(failed, mcp(Some("Couldn't click Next page"), vec![text("It's covered.")]));
    }

    /// One text alone is a call the worker refused, or all a CLI that joins a result's texts gives.
    #[test]
    fn one_text_or_none_has_no_summary() {
        assert_eq!(lifted("browser", "click", vec![text("One text")]), mcp(None, vec![text("One text")]));
        assert_eq!(lifted("browser", "click", Vec::new()), mcp(None, Vec::new()));
    }

    #[test]
    fn another_servers_tool_of_the_same_name_and_a_tool_the_browser_doesnt_have_are_left_alone() {
        let two = || vec![text("Clicked"), text("Done")];

        let others = [
            lifted("playwright", "click", two()),
            lifted("browser_mcp", "click", two()),
            lifted("browser", "drag", two()),
        ];

        assert_eq!(others, [mcp(None, two()), mcp(None, two()), mcp(None, two())]);
        let words = CallOutput::Words { text: "The browser is off.".into() };
        let call = Call::Mcp { server: "browser".into(), tool: "click".into(), input: json!({}) };
        assert_eq!(super::lifted(&call, words.clone()), words, "what isn't a tool server's result");
    }
}
