use protocol::capability::approvals::Asks;
use protocol::capability::calls::Call;
use protocol::capability::calls::call::{Command, Edit, Replace, Replaces, Runs};
use protocol::event::{About, EventBody};
use protocol::fixtures::{ApprovalRequest, approval_request, decided, deny, typed_command, typed_request};
use protocol::model::{AgentKind, SessionStatus};
use spec_screens::chats::{self, looked_around};
use test_hub::TestHub;
use test_hub::events::{
    command, denied as denied_with, first_turn, launched, replied, subagent, subagent_started, subagents_listed, text,
    typed_call, user_prompt, within,
};

use super::frame::{CHAT, QUESTION};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::typed_chats;
use super::worlds::{chat_with_a_server, chat_world, in_plan_mode, sidebar};

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "approval",
        hub: Some(|| in_plan_mode(chat_world(SessionStatus::WaitingApproval, chats::approval()))),
        frame: QUESTION,
        steps: &[Step::Select(FOCUS), Step::Click("question-answer-0")],
    },
    Screen {
        name: "approval-denied",
        hub: Some(|| in_plan_mode(chat_world(SessionStatus::Idle, denied()))),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "approval-full-access",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, removal(1))),
        frame: QUESTION,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "approval-denying",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, removal(3))),
        frame: QUESTION,
        steps: &[
            Step::Select(FOCUS),
            Step::Click("question-other"),
            Step::Type("Make the directory with mktemp -d, and delete that by its full path"),
        ],
    },
    Screen {
        name: "approval-edit",
        hub: Some(|| chat_world(SessionStatus::WaitingApproval, edit())),
        frame: QUESTION,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "approval-patch", hub: Some(codex_patching), frame: QUESTION, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "approval-mcp",
        hub: Some(|| in_plan_mode(chat_with_a_server(SessionStatus::WaitingApproval, filing()))),
        frame: QUESTION,
        steps: &[Step::Select(FOCUS)],
    },
];

fn filing() -> Vec<EventBody> {
    let call = typed_chats::filing_an_issue();
    first_turn(
        user_prompt("File the idea about saying why a train stopped."),
        [
            text("msg-1", "I'll file it."),
            typed_call("msg-2", "mcp-1", call.clone()),
            typed_request("approval-1", "mcp-1", call),
        ],
    )
}

/// A Codex chat waiting on approval of a patch, on a hub that describes its agents as the app's hub does, so the
/// request is asked as Codex takes an answer, which is without words.
fn codex_patching() -> TestHub {
    let mut events = started_patch();
    let call = Call::Patch(typed_chats::patch());
    events.push(typed_call("msg-2", "patch-1", call.clone()));
    events.push(typed_request("approval-1", "patch-1", call));
    patch_chat(SessionStatus::WaitingApproval, events)
}

pub(super) fn before_patch() -> TestHub {
    patch_chat(SessionStatus::Running, started_patch())
}

fn patch_chat(status: SessionStatus, events: Vec<EventBody>) -> TestHub {
    let hub = TestHub::builder().agents(agents::descriptions()).build();
    let focus = sidebar(&hub);
    hub.chat(&focus, status, events);
    for workspace in hub.workspaces() {
        for chat in hub.sessions(&workspace.id) {
            hub.update_session(&chat.id, |session| session.agent = AgentKind::Codex);
        }
    }
    hub
}

fn started_patch() -> Vec<EventBody> {
    first_turn(
        user_prompt("Add a `may_pass` to the signal, and a depot that uses it."),
        [text("msg-1", "I'll add it, and the depot.")],
    )
}

fn edit() -> Vec<EventBody> {
    let mut events = looked_around();
    events.push(text("msg-3", "I'll let Clippy run without asking, as the tests do."));
    let replace = Replace {
        old: "    \"allow\": [\n      \"Bash(cargo test:*)\"\n    ]".into(),
        new: "    \"allow\": [\n      \"Bash(cargo test:*)\",\n      \"Bash(cargo clippy:*)\"\n    ]".into(),
        replaces: Replaces::One,
    };
    let edit = Call::Edit(Edit { path: "/workspaces/aspen/.claude/settings.json".into(), edits: vec![replace] });
    events.push(typed_call("msg-4", "toolu-3", edit.clone()));
    let request = ApprovalRequest {
        about: About::Call("toolu-3".into()),
        ..approval_request("approval-1", Asks::Call { call: edit })
    };
    events.push(request.into());
    events
}

fn denied() -> Vec<EventBody> {
    let reply = "I'll leave the tests, then, and go by what the code says.";
    let instead = "Not yet. Read how the sidebar gets its records first";
    let mut events = chats::approval();
    events.push(decided("approval-1", deny(Some(instead))));
    events.push(denied_with("toolu-3", instead, Some(instead)));
    events.push(text("msg-5", reply));
    events.push(replied(reply, 41, 0.12));
    events
}

const LANES: [(&str, &str); 3] = [
    ("toolu-3", "Review lane: correctness"),
    ("toolu-4", "Review lane: tests"),
    ("toolu-5", "Review lane: architecture"),
];

const COMMAND: &str = "T=$PWD/.context/tmp/review; H=$PWD/target/review-harness/debug/guide-harness
rm -rf \"$(cat $T/last-run)\"; mkdir -p $T/r1/docs/guide
cat > $T/r1/docs/guide/README.md <<'END'
# Guide

- [A](a.md)
- [B](b.md)
END
$H $T/r1 $T/r1/out && sed -n '/<article>/,/<\\/article>/p' $T/r1/out/a/index.html";

/// In Claude's CLI's words.
const WHY: &str = "Dangerous rm operation on statically-unresolvable target: command substitution output";

fn removal(asking: usize) -> Vec<EventBody> {
    let mut events = looked_around();
    events.push(text("msg-3", "I'll have the change reviewed before going on."));
    for (call, lane) in LANES {
        let prompt = format!("Review the change for {}.", lane.trim_start_matches("Review lane: "));
        events.push(subagent("msg-4", call, "general-purpose", lane, &prompt, Runs::Background));
        events.push(subagent_started(call, "general-purpose", lane, &prompt));
    }
    events.push(subagents_listed(&LANES));
    for (call, _) in LANES {
        events.push(launched(call));
    }
    for (at, (call, _)) in LANES.iter().take(asking).enumerate() {
        let (run, approval) = (format!("toolu-run-{at}"), format!("approval-{at}"));
        let described = "Run the harness on a made-up guide and show what it draws";
        events.push(within(call, command(&format!("msg-run-{at}"), &run, COMMAND, Some(described))));
        let typed = Call::Command(Command { description: Some(described.to_string()), ..typed_command(COMMAND) });
        let request = ApprovalRequest {
            about: About::Call(run.as_str().into()),
            asked_by: Some((*call).into()),
            ..approval_request(&approval, Asks::Call { call: typed })
        };
        let request = request.because(WHY);
        events.push(request.into());
    }
    events
}
