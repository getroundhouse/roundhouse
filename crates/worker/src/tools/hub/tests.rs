use std::time::Duration;

use protocol::client::{ApiError, ErrorCode};
use protocol::event::diagnostic::LoginError;
use protocol::mcp;
use protocol::model::{ChatId, LoginToken, RunId};
use protocol::worker::agent_calls::ANSWER_WITHIN;
use protocol::worker::{
    BrowserAnswer, BrowserTool, ForwardMcp, ReadToolFiles, RenewAgentLogin, RenewedLogin, TOOL_FILE_TRANSFER,
    ToolFileKind, UseBrowser,
};
use tokio::time::Instant;

use super::calls::Unheard;
use crate::tools::Caller;
use crate::tools::stand_in_hub::{Answered, Asked, Hub};

fn forwarding(key: &str) -> ForwardMcp {
    ForwardMcp {
        turn: None,
        question_run: None,
        headers: protocol::fixtures::mcp::said(),
        body: "{}".into(),
        key: key.into(),
    }
}

fn answer() -> Answered {
    Answered::Mcp(mcp::Response { status: 202, body: None })
}

#[tokio::test(start_paused = true)]
async fn reconnecting_asks_again_for_a_computer_commands_status_but_never_runs_it_again() {
    use protocol::fixtures::mcp::body;
    use serde_json::json;

    let tool = |name: &str| {
        let body = String::from_utf8(body("tools/call", &json!({ "name": name, "arguments": {} }))).unwrap();
        ForwardMcp { body, ..forwarding(name) }
    };
    let (calls, mut hub) = Hub::connected();
    let caller = Caller::for_a_test("s");
    let run = tool("run_on_computer");
    let status = tool("get_computer_command");
    let disconnect = async {
        let pending = hub.next().await;
        assert_eq!(pending.asked, Asked::Mcp(run.clone()));
        hub.reconnect();
    };

    let (ran, ()) = tokio::join!(calls.forward(&caller, run.clone()), disconnect);
    assert!(matches!(ran, Err(Unheard::Uncertain)), "{ran:?}");
    assert!(hub.heard_nothing_more());
    hub.disconnect();
    assert!(matches!(calls.forward(&caller, run).await, Err(Unheard::Gone)));

    let answering = async {
        hub.reconnect();
        let lost = hub.next().await;
        hub.reconnect();
        let again = hub.next().await;
        assert_eq!(again.asked, lost.asked);
        again.answer(answer());
    };
    let (read, ()) = tokio::join!(biased; calls.forward(&caller, status.clone()), answering);
    assert_eq!(read.unwrap().unwrap().status, 202);
    drop(hub);
    assert!(matches!(calls.forward(&caller, status).await, Err(Unheard::Gone)));
}

/// The page can have moved on by then.
#[tokio::test]
async fn a_click_is_never_made_again_and_a_look_at_the_page_is() {
    let (calls, mut hub) = Hub::connected();
    let caller = Caller::for_a_test("s");
    let press = || UseBrowser { tool: BrowserTool::PressKey { key: "Enter".into() }, key: Some("op".into()) };
    let look = UseBrowser { tool: BrowserTool::TakeScreenshot, key: None };
    let answering = async {
        hub.next().await;
        hub.next().await;
        hub.reconnect();
        let again = hub.next().await;
        assert_eq!(again.asked, Asked::Browser(look.clone()));
        again.answer(Answered::Browser(BrowserAnswer::said("shown")));
    };

    let (pressed, looked, ()) =
        tokio::join!(calls.use_browser(&caller, press()), calls.use_browser(&caller, look.clone()), answering);
    hub.disconnect();
    let between_hubs = calls.use_browser(&caller, press()).await;

    assert!(matches!(pressed, Err(Unheard::Uncertain)), "{pressed:?}");
    assert_eq!(looked.unwrap().unwrap().text, "shown");
    assert!(matches!(between_hubs, Err(Unheard::Gone)));
    assert!(hub.heard_nothing_more());
}

#[tokio::test(start_paused = true)]
async fn only_the_call_whose_files_are_read_gets_more_time_and_a_reconnect_cannot_extend_it_again() {
    let (calls, mut hub) = Hub::connected();
    let caller = Caller::for_a_test("s");
    let start = Instant::now();
    let late = async |key: &str| {
        let heard = calls.forward(&caller, forwarding(key)).await;
        assert!(matches!(heard, Err(Unheard::Late(_))), "{heard:?}");
        start.elapsed()
    };
    let files = ReadToolFiles {
        chat_id: "s".into(),
        key: "files".into(),
        paths: vec!["a".into()],
        kind: ToolFileKind::Required,
    };
    let plain = async {
        let elapsed = late("plain").await;
        assert!(calls.worktree_for(&files).is_some());
        hub.reconnect();
        elapsed
    };
    let reading = async {
        while calls.worktree_for(&files).is_none() {
            tokio::task::yield_now().await;
        }
    };

    let (plain, read, ()) = tokio::join!(plain, late("files"), reading);

    assert_eq!(plain.as_secs(), ANSWER_WITHIN.as_secs());
    assert_eq!(read.as_secs(), (ANSWER_WITHIN + TOOL_FILE_TRANSFER).as_secs());
    assert!(calls.worktree_for(&files).is_none(), "its files can still be read");
}

#[tokio::test(start_paused = true)]
async fn a_login_that_isnt_renewed_says_whether_the_account_the_hub_or_the_time_was_why() {
    let (calls, mut hub) = Hub::connected();
    let chat = ChatId::from("s");
    let renew = || {
        let previous = LoginToken::new("made-up");
        calls.renew_login(&chat, RenewAgentLogin { attempt: Some(7), run: RunId::new(2), previous, can_reuse: true })
    };
    for (code, expected) in [(ErrorCode::Conflict, LoginError::Account), (ErrorCode::Unavailable, LoginError::Renewal)]
    {
        let answering = async { hub.next().await.answer(Answered::Refused(ApiError::new(code, "made-up"))) };
        let (renewed, ()) = tokio::join!(renew(), answering);
        assert_eq!(renewed.unwrap_err(), expected);
    }
    let login = RenewedLogin { token: LoginToken::new("another"), supply: Some(3) };
    let answering = async { hub.next().await.answer(Answered::Login(login.clone())) };
    let (renewed, ()) = tokio::join!(renew(), answering);
    assert_eq!(renewed.unwrap(), login);

    assert_eq!(renew().await.unwrap_err(), LoginError::Timeout);
    drop(hub);
    assert_eq!(renew().await.unwrap_err(), LoginError::Unreachable);
}

/// A chat's first call asks, then starts its helper and waits for its action, all inside the 60 seconds Claude gives
/// a tool call, as `docs/reference/claude-cli.md` says, so the agent hears why it failed.
#[test]
fn a_first_use_of_an_app_ends_inside_claudes_limit() {
    let computer::Limits { start, action, .. } = computer::Limits::PRODUCT;
    assert!(protocol::worker::v7::RPC_TIMEOUT + start + action < Duration::from_mins(1));
}
