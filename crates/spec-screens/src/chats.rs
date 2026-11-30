//! What the screens' chats say. It's all made up, mostly about a change this repo might make, so it reads like real
//! work.

use protocol::attachment::Attachment;
use protocol::capability::approvals::Asks;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::Command;
use protocol::capability::output::{Todo, TodoList, TodoStatus};
use protocol::event::{AgentRunState, AgentTask, EventBody, TaskKind, TurnOutcome};
use protocol::fixtures::{self, ApprovalRequest, approval_request};
use protocol::model::{MessageId, ToolUseId};
use protocol::prompt::Prompt;
use protocol::tail::{BlockKind, Tail, TailBlock, TailMessage};
use serde_json::json;

use client_core::fake_hub::events::{
    command, first_turn, in_background, mcp, mcp_said, monitor, printed, read, read_back, replied, said, text, thought,
    user_prompt,
};
use protocol::prompt::PromptFrom;

const ASK: &str = "The sidebar should show each workspace's PR state. Where would that come from?";

/// The reply that ends [`finished`].
const REPLY: &str = "The sidebar only knows what's in `Workspace`, so the PR state has to reach it through the feed.\n\n\
     **Two ways to get it there:**\n\n\
     1. The hub asks GitHub for each workspace's branch, and puts the answer on `Workspace`. Every client gets it from \
     the feed, and GitHub is asked once.\n\
     2. Each client asks GitHub itself, the way the header's PR button does now.\n\n\
     I'd go with the first. The field would look like this:\n\n\
     ```rust\npub struct Workspace {\n    // ...\n    /// As the hub last saw it. `None` if there isn't one.\n    \
     pub pull_request: Option<PullRequest>,\n}\n```";

/// The line [`finished`] ends with, its tenth event.
pub const FINISHED_TURN_END: &str = "turn-end/event/10/0";

/// A turn that's over: a prompt, two tools and a reply with a list and some code.
pub fn finished() -> Vec<EventBody> {
    let mut events = looked_around();
    events.push(text("msg-3", REPLY));
    events.push(replied(REPLY, 106, 0.21));
    events
}

/// A turn that's over with the test run it started still going in the background, which the agent comes back to.
pub fn background() -> Vec<EventBody> {
    let reply = "The full test suite is running in the background, since it takes a few minutes. I'll pick up again \
                 when it finishes, or sooner if something fails.";
    let mut events = started_in_background();
    events.extend([text("msg-5", reply), replied(reply, 31, 0.14)]);
    events
}

/// Partway through a turn, with the test run it started, and a monitor watching it, going in the background.
pub fn started_in_background() -> Vec<EventBody> {
    let mut events = looked_around();
    events.push(in_background("msg-3", "toolu-3", "cargo test --workspace", "Run the full test suite"));
    let suite = AgentTask {
        description: Some("Run the full test suite".to_string()),
        call: Some("toolu-3".into()),
        ..AgentTask::new("b1", TaskKind::Command)
    };
    events.push(EventBody::AgentTasks { tasks: vec![suite.clone()], stopped: Vec::new() });
    events.push(printed("toolu-3", "Command running in background with ID: b1"));
    let watch = "tail -f target/test.log | grep --line-buffered FAILED";
    events.push(monitor("msg-4", "toolu-4", watch, "Watch the run for failures", Some(600_000)));
    let watcher = AgentTask {
        description: Some("Watch the run for failures".to_string()),
        call: Some("toolu-4".into()),
        ..AgentTask::new("b2", TaskKind::Monitor)
    };
    events.push(EventBody::AgentTasks { tasks: vec![suite, watcher], stopped: Vec::new() });
    events.push(said("toolu-4", "Monitor started (task b2). You will be notified on each event."));
    events
}

/// A turn that's over with the agent waiting in the background on its pull request's checks, through the worker's tool,
/// to queue it once they pass.
pub fn waiting() -> Vec<EventBody> {
    let reply = "I've opened #182. I'm waiting on its checks in the background, and I'll add it to the merge queue once \
                 they pass.";
    let wait = AgentTask {
        description: Some("roundhouse/wait_for_pull_requests".to_string()),
        call: Some("toolu-1".into()),
        ..AgentTask::new("w1", TaskKind::Wait)
    };
    first_turn(
        user_prompt("Open a PR for this, and queue it once its checks pass."),
        [
            mcp(
                "msg-1",
                "toolu-1",
                "roundhouse",
                "wait_for_pull_requests",
                json!({ "pull_requests": [182], "until": "required_checks" }),
            ),
            EventBody::AgentTasks { tasks: vec![wait], stopped: Vec::new() },
            mcp_said("toolu-1", "The task w1 was moved to the background.", false),
            text("msg-2", reply),
            replied(reply, 41, 0.12),
        ],
    )
}

/// A short turn that's over: a prompt and a reply, and nothing else.
pub fn answered(prompt: &str, reply: &str) -> Vec<EventBody> {
    first_turn(user_prompt(prompt), [text("msg-1", reply), replied(reply, 9, 0.04)])
}

/// The reply that ends [`attached`].
const ATTACHED_REPLY: &str = "The badge comes after the name in the row, but the name isn't allowed to shrink, so at \
     this width the badge is pushed over it rather than the name being cut short. Letting the name shrink and end in \
     an ellipsis, with the badge kept at its own width, fixes it.";

/// A prompt carrying a screenshot and a log, and the reply to it.
pub fn attached(attachments: Vec<Attachment>) -> Vec<EventBody> {
    first_turn(
        EventBody::UserPrompt {
            client_msg_id: None,
            prompt: Prompt::carrying(
                "When the sidebar is narrow, the PR badge runs over the workspace's name. This is how it looks, \
                   with the layout log."
                    .to_string(),
                attachments,
            ),
            from: PromptFrom::Person,
        },
        [text("msg-1", ATTACHED_REPLY), replied(ATTACHED_REPLY, 21, 0.08)],
    )
}

pub const LAYOUT_LOG: &str = "\
row aspen: width 212, name 148 (min 148), badge 58
row aspen: overflow 6 px, badge moved left over the name
";

/// Partway through a turn, with a reply still being written. The rest of it is [`streaming_tail`].
pub fn streaming() -> Vec<EventBody> {
    let mut events = looked_around();
    events.push(EventBody::AgentState { state: AgentRunState::Running });
    events
}

pub fn streaming_tail() -> Tail {
    writing(
        "msg-3",
        BlockKind::Text,
        "The feed already sends the whole `Workspace` record whenever it changes, so a new field reaches every client \
         without anything else. What it doesn't have yet is a way to",
    )
}

/// The next call [`started_in_background`] is writing, which doesn't show until it's recorded.
pub fn calling_tail() -> Tail {
    let mut tail = writing("msg-5", BlockKind::ToolUse, r#"{"command": "cargo test -p desk"#);
    tail.messages[0].blocks[0].tool_name = Some("Bash".to_string());
    tail
}

/// A message the agent is still writing, with one block of `kind` so far.
fn writing(message: &str, kind: BlockKind, text: &str) -> Tail {
    Tail {
        messages: vec![TailMessage {
            run: None,
            message_id: MessageId::from(message),
            subagent: None,
            blocks: vec![TailBlock { index: 0, kind, tool_name: None, text: text.to_string() }],
        }],
        ..Tail::default()
    }
}

/// Waiting for someone to allow a command, as an agent that's planning asks before it runs one.
pub fn approval() -> Vec<EventBody> {
    let mut events = looked_around();
    for event in &mut events {
        if let EventBody::AgentInit { mode, .. } = event {
            *mode = Some(protocol::fixtures::plan_mode());
        }
    }
    events
        .push(text("msg-3", "I'll run the desktop app's UI tests before changing anything, to see where they stand."));
    events.push(command("msg-4", "toolu-3", "cargo test -p desktop --test ui", None));
    let run = Command {
        description: Some("Run the desktop UI tests".to_string()),
        ..fixtures::typed_command("cargo test -p desktop --test ui")
    };
    events.push(
        ApprovalRequest {
            tool_use_id: Some(ToolUseId::from("toolu-3")),
            ..approval_request("approval-1", Asks::Call { call: Call::Command(run) })
        }
        .into(),
    );
    events
}

/// Running the UI tests, with a prompt sent meanwhile that the agent takes once they finish.
pub fn steered() -> Vec<EventBody> {
    let mut events = looked_around();
    events
        .push(text("msg-3", "I'll run the desktop app's UI tests before changing anything, to see where they stand."));
    events.push(command("msg-4", "toolu-3", "cargo test -p desktop --test ui", None));
    events.push(EventBody::UserPrompt {
        client_msg_id: None,
        prompt: Prompt::new("Only the sidebar's tests matter here, so skip the rest next time."),
        from: PromptFrom::Person,
    });
    events
}

/// Stopped partway, after looking around.
pub fn stopped() -> Vec<EventBody> {
    let mut events = looked_around();
    events.push(EventBody::TurnEnded {
        outcome: TurnOutcome::Cancelled,
        result: None,
        errors: Vec::new(),
        duration_ms: Some(21_000),
        cost_usd: Some(0.09),
        num_turns: Some(2),
        started_at_ms: None,
        models: Vec::new(),
        tokens: None,
        only_compacted: false,
        request_failed: false,
    });
    events
}

const FIRST_THOUGHT: &str = "**The test says a train should slow at caution, not stop. `approach` brakes whenever the \
                             signal isn't clear, so it treats caution like stop.**

That's the bug: it should brake only at stop, and slow at caution. I'll check how `brake` and `slow` differ before \
changing it, since `slow` might need a speed.";

/// Thinking between calls, about the signalling crate the tool calls' chats work on: a long thought opened, and a
/// short one closed.
pub fn thinking() -> Vec<EventBody> {
    let reply = "The train treats caution as stop: `approach` brakes for any signal that isn't clear. It should brake \
                 only at stop, and slow to half speed at caution.";
    let mut events = thought_then_read();
    events.extend([
        thought("msg-3", "`slow` takes a target speed, so caution can pass half the line speed."),
        text("msg-4", reply),
        replied(reply, 18, 0.07),
    ]);
    events
}

/// Partway through [`thinking`], with its second thought still being written. The rest of it is
/// [`thinking_tail`].
pub fn thinking_so_far() -> Vec<EventBody> {
    let mut events = thought_then_read();
    events.push(EventBody::AgentState { state: AgentRunState::Running });
    events
}

/// Partway through a thought, with a prompt sent as it began, which the agent reads once it's done.
pub fn steered_thinking() -> Vec<EventBody> {
    let mut events = thinking_so_far();
    events.push(user_prompt("The depot test sets the caution speed to 10, if that helps."));
    events
}

pub fn thinking_tail() -> Tail {
    writing("msg-3", BlockKind::Thinking, "So slow takes a target speed, and caution can pass half the line")
}

/// The prompt, a thought about it, and a look at the code it's about.
fn thought_then_read() -> Vec<EventBody> {
    first_turn(
        user_prompt("Why does the train stop at a caution signal in the depot test?"),
        [
            thought("msg-1", FIRST_THOUGHT),
            read("msg-2", "toolu-1", "/workspaces/aspen/crates/signals/src/train.rs"),
            read_back(
                "toolu-1",
                52,
                "    fn approach(&mut self, signal: Aspect) {\n        if signal != Aspect::Clear {\n            self.brake();",
            ),
        ],
    )
}

/// The start every chat here shares: the prompt, a search and a file read.
pub fn looked_around() -> Vec<EventBody> {
    let mut events = first_turn(
        user_prompt(ASK),
        [
            EventBody::AgentInit {
                agent_session_id: None,
                model: Some("claude-opus".to_string()),
                cwd: Some("/workspaces/aspen".to_string()),
                mode: Some(protocol::fixtures::full_access()),
                agent_version: None,
            },
            text("msg-1", "I'll start with how the sidebar gets its records."),
        ],
    );
    events.push(command(
        "msg-1",
        "toolu-1",
        "rg -n 'HubNotice::Workspace' crates apps",
        Some("Find where workspace notices go"),
    ));
    events.push(printed("toolu-1", "crates/hub/src/hub/workspaces.rs:224:        .inspect(|workspace| self.notify(HubNotice::Workspace(workspace.clone())))\n\
         apps/desktop/src/app.rs:212:            HubNotice::Workspace(workspace) => {"));
    events.push(read("msg-2", "toolu-2", "/workspaces/aspen/apps/desktop/src/sidebar.rs"));
    events.push(read_back(
        "toolu-2",
        1,
        "//! Workspaces grouped by repository, each with its status.\n\nuse gpui_kit::component::button::{Button, ButtonVariants as _};",
    ));
    events
}

pub const SETUP_LOG: &str = "\
$ cp ../.env.example .env
$ pnpm install --frozen-lockfile
Lockfile is up to date, resolution step is skipped
Progress: resolved 1, reused 0, downloaded 0, added 0
 ERR_PNPM_FETCH_404  GET https://registry.example.com/@signal-box%2Fschedule: Not Found - 404

This error happened while installing a direct dependency of /workspaces/aspen

@signal-box/schedule is not in the npm registry, or you have no permission to fetch it.
setup exited with code 1";

fn step(text: &str, status: TodoStatus, doing: Option<&str>) -> Todo {
    Todo { id: None, text: text.into(), status, doing: doing.map(Into::into), priority: None, after: Vec::new() }
}

/// An active step list midway through a task, with all four step states and a brief note.
pub fn steps_active() -> TodoList {
    TodoList {
        items: vec![
            step("Add pull_request to Workspace record", TodoStatus::Done, None),
            step("Draw PR state badge in sidebar rows", TodoStatus::Done, None),
            step(
                "Run workspace tests and galleries",
                TodoStatus::InProgress,
                Some("Running workspace tests and galleries"),
            ),
            step("Update sidebar spec and guide pages", TodoStatus::Pending, None),
            step("Keep legacy badge fallback", TodoStatus::Cancelled, None),
        ],
        note: Some("Reordered after finding a failing policy test.".into()),
    }
}

/// A finished step list once every remaining step is done, settling to a quiet summary until the next prompt.
pub fn steps_done() -> TodoList {
    TodoList {
        items: vec![
            step("Add pull_request to Workspace record", TodoStatus::Done, None),
            step("Draw PR state badge in sidebar rows", TodoStatus::Done, None),
            step("Run workspace tests and galleries", TodoStatus::Done, None),
            step("Update sidebar spec and guide pages", TodoStatus::Done, None),
            step("Keep legacy badge fallback", TodoStatus::Cancelled, None),
        ],
        note: None,
    }
}
