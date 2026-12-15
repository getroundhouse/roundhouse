#![cfg(test)]

use protocol::capability::calls::call::Runs;
use protocol::event::{AgentTask, EventBody, TaskKind};
use protocol::model::SessionStatus;
use test_hub::TestHub;
use test_hub::events::{
    command, first_turn, in_background, launched, monitor, printed, replied, said, subagent, subagent_started, task,
    text, undescribed, user_prompt,
};

use super::frame::{CHAT, Frame, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worlds::{calls_and_follows, chat_world, several_follows};

/// The background tasks' lines, from the first to the last, without the calls above that started them.
const LINES: Frame = Frame::Around(Part::Line("6 subagents"), &[Part::Line("2 monitors")]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen {
        name: "calls-and-follows-open",
        hub: Some(calls_and_follows),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Click("calls/event/3/0"), Step::Open("5 follows"), Step::MoveAway],
    },
    Screen { name: "following-several", hub: Some(several_follows), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "following-several-open",
        hub: Some(several_follows),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::Open("9 follows")],
    },
    Screen {
        name: "background-five",
        hub: Some(|| left_going(&[(TaskKind::Subagent, 3), (TaskKind::Command, 1), (TaskKind::Monitor, 1)])),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen {
        name: "background-undescribed",
        hub: Some(|| chat_world(SessionStatus::Background, left_undescribed())),
        frame: CHAT,
        steps: &[Step::Select(FOCUS)],
    },
    Screen { name: "background-many", hub: Some(|| left_going(MANY)), frame: LINES, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "background-many-open",
        hub: Some(|| left_going(MANY)),
        frame: LINES,
        steps: &[Step::Select(FOCUS), Step::Open("6 subagents")],
    },
];

const MANY: &[(TaskKind, usize)] = &[(TaskKind::Subagent, 6), (TaskKind::Command, 5), (TaskKind::Monitor, 2)];

const CRATES: [&str; 6] = ["Signals", "Depot", "Timetable", "Trains", "Points", "Platforms"];

const COMMANDS: [(&str, &str); 5] = [
    ("Run the full test suite", "cargo test --workspace"),
    ("Wait for checks on the four pull requests", "tools/wait-for-checks.sh 201 202 203 204"),
    ("Poll the merge queue until both merge or one stops", "tools/poll-queue.sh 201 202"),
    ("Wait for the depot's pull request to merge or close", "gh pr view 202 --json state --watch"),
    ("Wait again for checks on the three stacked pull requests", "tools/wait-for-checks.sh 205 206 207"),
];

const MONITORS: [(&str, &str); 3] = [
    ("Watch the run for failures", "tail -f target/test.log | grep --line-buffered FAILED"),
    ("Watch the merge queue for a pull request leaving it", "tools/watch-queue.sh --left"),
    ("Watch the hub's log for a worker restarting", "tail -f hub.log | grep --line-buffered 'worker started'"),
];

fn starting(kind: TaskKind, at: usize, call: &str) -> (Vec<EventBody>, AgentTask) {
    let message = format!("msg-{call}");
    let (what_for, events) = match kind {
        TaskKind::Subagent => {
            let of = CRATES[at % CRATES.len()];
            let what_for = format!("{of}: typed aspects");
            let prompt = format!("Move the {of} crate over to typed aspects, and open a pull request for it.");
            let events = vec![
                subagent(&message, call, "general-purpose", &what_for, &prompt, Runs::Background),
                subagent_started(call, "general-purpose", &what_for, &prompt),
                launched(call),
            ];
            (what_for, events)
        }
        TaskKind::Monitor => {
            let (what_for, command) = MONITORS[at % MONITORS.len()];
            let heard = "Monitor started. You will be notified on each event.";
            (what_for.to_string(), vec![monitor(&message, call, command, what_for, Some(600_000)), said(call, heard)])
        }
        TaskKind::Command | TaskKind::Wait => {
            let (what_for, command) = COMMANDS[at % COMMANDS.len()];
            let heard = "Command running in background.";
            (what_for.to_string(), vec![in_background(&message, call, command, what_for), printed(call, heard)])
        }
    };
    (events, task(kind, call, &what_for))
}

fn started(kinds: &[(TaskKind, usize)]) -> Vec<EventBody> {
    let mut events = first_turn(
        user_prompt("Move every crate over to typed aspects, a pull request for each, and get them merged."),
        [text("msg-1", "I'll give each crate its own agent, and watch their pull requests through the queue.")],
    );
    let mut tasks = Vec::new();
    for (kind, count) in kinds {
        for at in 0..*count {
            let (calls, task) = starting(*kind, at, &format!("toolu-{}", tasks.len() + 1));
            events.extend(calls);
            tasks.push(task);
        }
    }
    events.push(EventBody::AgentTasks { tasks, stopped: Vec::new() });
    events
}

/// The agent doesn't say what it's for, and its first line is longer than a line has room for.
const SCRIPT: &str = "cd /workspaces/aspen && cargo test -p signals -p depot -p timetable -p trains -p points \
                      -p platforms -- --include-ignored && python3 - <<'EOF'\nfrom pathlib import Path\n\
                      p = Path('crates/depot/src/points.rs')\np.write_text(p.read_text().replace('Stop', 'Caution'))\nEOF";

fn left_undescribed() -> Vec<EventBody> {
    let reply = "Both are going. I'll pick up again as each one finishes.";
    let run = |call: &str, ran: &str| command("msg-1", call, ran, None);
    first_turn(
        user_prompt("Run the tests, then swap the aspects in the points."),
        [
            run("toolu-1", "cargo test --workspace"),
            printed("toolu-1", "Command running in background."),
            run("toolu-2", SCRIPT),
            printed("toolu-2", "Command running in background."),
            EventBody::AgentTasks {
                tasks: vec![undescribed("toolu-1", "cargo test --workspace"), undescribed("toolu-2", SCRIPT)],
                stopped: Vec::new(),
            },
            text("msg-2", reply),
            replied(reply, 12, 0.08),
        ],
    )
}

fn left_going(kinds: &[(TaskKind, usize)]) -> TestHub {
    let reply = "They're all at work. I'll pick up again as each one reports, or sooner if a check fails.";
    let mut events = started(kinds);
    events.extend([text("msg-2", reply), replied(reply, 48, 0.37)]);
    chat_world(SessionStatus::Background, events)
}
