//! What a running agent needs from the hub, which its worker asks for it. `chat` and `run` say whose agent it is. The
//! hub answers only the run its chat is on, over the worker's current connection, and refuses any other with
//! [`ErrorCode::Unavailable`](crate::client::ErrorCode::Unavailable).
//!
//! The worker checks the token an agent's CLI calls with, which belongs to the chat and outlasts each run. So `run` is
//! the one the worker last launched there, whichever process called.

use std::time::Duration;

use super::{
    AskForToolAccess, BrowserAnswer, ForwardMcp, ProxiedServer, REVIEW_WITHIN, RenewAgentLogin, RenewToolServer,
    RenewedLogin, TOOL_FILE_TRANSFER, ToolAccess, UseBrowser,
};
use crate::client::ApiError;
use crate::mcp;
use crate::model::{ChatId, RunId};

/// The hub answers most calls in seconds, even when it reads GitHub.
pub const ANSWER_WITHIN: Duration = Duration::from_mins(1);

/// Longer than any CLI waits for a tool by default, since the first call can wait for the hub to download Chrome.
pub const BROWSER_WITHIN: Duration = Duration::from_mins(10);

/// The most any request can take. [`ForwardMcp::answer_within`] says how long to wait for each.
const FORWARD_WITHIN: Duration = ANSWER_WITHIN.saturating_add(REVIEW_WITHIN).saturating_add(TOOL_FILE_TRANSFER);

#[rrpc::service]
pub trait AgentCalls {
    /// A retry with the same key joins the call or gets its result. Never retry `run_on_computer` across a
    /// disconnect. The next hub may have no record of a command that ran.
    #[rpc(timeout = FORWARD_WITHIN)]
    fn forward_mcp(chat: ChatId, run: RunId, request: ForwardMcp) -> Command<Result<mcp::Response, ApiError>>;

    /// Never send a call that [changes](super::BrowserTool::changes) something again once its answer is lost, since
    /// the page can have moved on.
    #[rpc(timeout = BROWSER_WITHIN)]
    fn use_browser(chat: ChatId, run: RunId, request: UseBrowser) -> Command<Result<BrowserAnswer, ApiError>>;

    /// Safe to send again. The hub renews one refused token once.
    #[rpc(timeout = ANSWER_WITHIN)]
    fn renew_tool_server(
        chat: ChatId,
        run: RunId,
        request: RenewToolServer,
    ) -> Command<Result<ProxiedServer, ApiError>>;

    /// Safe to send again.
    #[rpc(timeout = ANSWER_WITHIN)]
    fn ask_for_tool_access(
        chat: ChatId,
        run: RunId,
        request: AskForToolAccess,
    ) -> Command<Result<ToolAccess, ApiError>>;

    /// Safe to send again. `Conflict`, `NotFound` and `Unauthorized` are about the account. With any other error, the
    /// account may still work.
    #[rpc(timeout = ANSWER_WITHIN)]
    fn renew_agent_login(chat: ChatId, request: RenewAgentLogin) -> Command<Result<RenewedLogin, ApiError>>;
}

impl ForwardMcp {
    /// Once the hub asks for the files a request names, allow [`TOOL_FILE_TRANSFER`] more.
    pub fn answer_within(&self) -> Duration {
        if self.waits_for_review() { ANSWER_WITHIN + REVIEW_WITHIN } else { ANSWER_WITHIN }
    }
}

#[cfg(test)]
mod tests {
    use rrpc::minicbor::{Decode, Encode, decode, to_vec};
    use serde_json::json;

    use super::*;
    use crate::attachment::MediaType;
    use crate::mcp::{Headers, Response, Said};
    use crate::model::ToolScopes;
    use crate::worker::{
        BrowserElement, BrowserTool, CONFIGURE_HUB, CONFIGURE_PROJECT, FormField, PageImage, PageImageBytes,
        TokenNumber,
    };

    fn read_back<T: Encode<()> + for<'a> Decode<'a, ()> + PartialEq + std::fmt::Debug>(sent: &T) {
        assert_eq!(decode::<T>(&to_vec(sent).unwrap()).unwrap(), *sent);
    }

    fn calling(tool: &str) -> ForwardMcp {
        ForwardMcp {
            turn: None,
            key: "k-1".into(),
            headers: Headers {
                version: Said::Value(mcp::VERSION.into()),
                method: Said::Unreadable,
                name: Said::Value(tool.into()),
            },
            question_run: Some(RunId::new(4)),
            body: r#"{"jsonrpc":"2.0"}"#.into(),
        }
    }

    #[test]
    fn requests_and_answers_read_back_as_they_were_sent() {
        read_back(&calling("get_chat"));
        read_back(&Response {
            status: 200,
            body: Some(json!({"result": {"n": 1.5, "none": null, "of": [true, "é"]}})),
        });
        read_back(&Response { status: 202, body: None });

        let fields = vec![FormField { element: BrowserElement::new(7), value: "x".into() }];
        read_back(&UseBrowser { tool: BrowserTool::FillForm { fields }, key: Some("k-2".into()) });
        read_back(&UseBrowser { tool: BrowserTool::TakeScreenshot, key: None });
        let image = PageImage { media_type: MediaType::Png, data: PageImageBytes::new(vec![0, 255]) };
        read_back(&BrowserAnswer { image: Some(image), ..BrowserAnswer::failed("no") });

        let (server, refused) = ("t-1".into(), TokenNumber::FIRST);
        read_back(&AskForToolAccess { server, refused, wants: ToolScopes::of(["read", "write"]) });
    }

    #[test]
    fn access_a_server_wants_is_bounded_as_its_read() {
        let sent: Vec<String> = (0..1000).map(|n| format!("scope-{n}")).chain(["not a scope".into()]).collect();

        let read: ToolScopes = decode(&to_vec(&sent).unwrap()).unwrap();

        assert_eq!(read, ToolScopes::of(&sent));
        assert!(read.iter().len() < sent.len());
    }

    #[test]
    fn only_a_change_to_settings_waits_for_the_person() {
        use crate::fixtures::mcp::{body, said};

        // An older client names the tool only in the body.
        let in_body = |tool: &str| ForwardMcp {
            turn: None,
            headers: said(),
            body: String::from_utf8(body("tools/call", &json!({"name": tool, "arguments": {}}))).unwrap(),
            ..calling(tool)
        };
        for named in [calling, in_body] {
            assert_eq!(named("get_project").answer_within(), ANSWER_WITHIN);
            for change in [CONFIGURE_PROJECT, CONFIGURE_HUB, "update_project"] {
                assert_eq!(named(change).answer_within(), ANSWER_WITHIN + REVIEW_WITHIN);
            }
        }
    }

    #[test]
    fn every_call_is_attempted_once() {
        let spec = crate::worker::v7::WorkerToHub::spec();
        for (name, within) in [
            ("AgentCalls.forward_mcp", FORWARD_WITHIN),
            ("AgentCalls.use_browser", BROWSER_WITHIN),
            ("AgentCalls.renew_tool_server", ANSWER_WITHIN),
            ("AgentCalls.ask_for_tool_access", ANSWER_WITHIN),
            ("AgentCalls.renew_agent_login", ANSWER_WITHIN),
        ] {
            let method = spec.method(name).unwrap();
            assert_eq!((method.kind, method.timeout), (rrpc::Kind::Command, Some(within)), "{name}");
        }
    }
}
