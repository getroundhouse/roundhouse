//! A wait's line has a pull request's icon, since its call's plug says nothing of what it waited on.

use ::transcript::calls::UNDESCRIBED;
use client_core::tasks::Says;
use client_core::tool_servers::ToolServerNames;
use client_core::waits::{watched, why_it_ended};
use gpui_kit::assets::IconName;
use gpui_kit::{AnyElement, App, ElementId, IntoElement as _, ParentElement as _, Styled as _};
use protocol::client::reader::Item;
use protocol::event::{EndedTask, TaskKind, TaskOutcome};

use super::around::Around;
use super::line::{CallLine, call_line};
use super::tools::{agent, command, typed};
use super::{Shared, empty, row};
use crate::item_key::ItemKey;
use crate::task_lines::TaskGroup;

/// Each at the time the turn started, since that's when the agent heard.
pub(super) fn lines(item: &Item, tasks: &[EndedTask], around: &Around, shared: &Shared, cx: &App) -> AnyElement {
    if tasks.is_empty() {
        return empty();
    }
    let at = look::day_and_time(item.recorded_at_ms, cx);
    let lines = tasks.iter().enumerate().map(|(ix, ended)| {
        let line = line(
            ended,
            &around.tool_servers,
            at.as_deref(),
            ItemKey::Event(item.order.id.seq, ix).element("ended-task"),
        );
        let task = &ended.task;
        let open = agent::Opens::task(task).map(|opens| {
            let id = ItemKey::Event(item.order.id.seq, ix).element("ended-task-open");
            agent::open_tab(id, opens, &agent::tab_title(task, &around.tool_servers), &shared.this)
        });
        let line = match open {
            Some(open) => line.action(open),
            None => line,
        };
        line.placed_with(&shared.line_text)
    });
    // Spaced as a message of only calls is, since they read as calls' lines.
    row().pb(look::Space::Small).children(lines).into_any_element()
}

/// It doesn't open, since what the task did is in its own tab.
pub(super) fn line(ended: &EndedTask, names: &ToolServerNames, at: Option<&str>, id: ElementId) -> CallLine {
    let (icon, says, how) = words(ended, names);
    let note = at.map_or_else(|| how.to_string(), |at| format!("{how} \u{b7} {at}"));
    let line = match &says {
        Says::For(what) => call_line(id, icon, what.clone()),
        Says::Runs(command) => call_line(id, icon, UNDESCRIBED)
            .copies(ended.task.command.as_deref().unwrap_or(command).trim().to_string())
            .pill(command.clone()),
    };
    let title = says.into_words();
    let label = at.map_or_else(|| format!("{title}, {how}"), |at| format!("{title}, {how}, {at}"));
    line.note(note).opens(false).accessibility_label(label)
}

/// A wait's come from the hub's record of it, since the agent's word for what a wait is for is its tool's name, and for
/// how it ended, only that its tool answered.
fn words(ended: &EndedTask, names: &ToolServerNames) -> (IconName, Says, &'static str) {
    let (task, how) = (&ended.task, how_it_ended(ended.outcome));
    let (icon, group) = match task.kind {
        TaskKind::Subagent => (agent::ICON, TaskGroup::Subagents),
        TaskKind::Command => (command::ICON, TaskGroup::Commands),
        TaskKind::Monitor => (typed::ICON, TaskGroup::Monitors),
        TaskKind::Wait => {
            let watching = ended.wait.as_ref().map(|wait| (watched(&wait.watching), wait.ended));
            let (what, how) = match watching {
                Some((what, ended)) => (what, ended.map_or(how, |ended| why_it_ended(ended.how))),
                None => ("a pull request".to_string(), how),
            };
            return (IconName::GitPullRequest, Says::For(format!("Waited on {what}")), how);
        }
    };
    (icon, Says::of(task, names).unwrap_or_else(|| Says::For(group.one().to_string())), how)
}

pub(super) fn how_it_ended(outcome: TaskOutcome) -> &'static str {
    match outcome {
        TaskOutcome::Finished => "Finished",
        TaskOutcome::Failed => "Failed",
        TaskOutcome::Stopped => "Stopped",
        TaskOutcome::Unknown => "Ended",
    }
}

#[cfg(test)]
mod tests {
    use client_core::tool_servers::ToolServerNames;
    use protocol::event::{AgentTask, EndedTask, TaskKind, TaskOutcome, TaskTool};
    use protocol::model::{EndedWait, FollowEnd, FollowEnded};

    use super::words;

    fn ended(kind: TaskKind, description: Option<&str>, outcome: TaskOutcome) -> EndedTask {
        let task = AgentTask {
            description: description.map(str::to_string),
            call: Some("toolu-1".into()),
            ..AgentTask::new("t1", kind)
        };
        EndedTask { task, outcome, wait: None }
    }

    #[test]
    fn a_tasks_line_says_what_the_agent_said_its_for_and_how_it_ended() {
        let said = |task: &EndedTask| {
            let (_, title, how) = words(task, &ToolServerNames::default());
            (title.into_words(), how)
        };
        let review = ended(TaskKind::Subagent, Some("Review the depot's design"), TaskOutcome::Stopped);
        assert_eq!(said(&review), ("Review the depot's design".to_string(), "Stopped"));
        let tests = ended(TaskKind::Command, None, TaskOutcome::Failed);
        assert_eq!(said(&tests), ("A command".to_string(), "Failed"), "what one says the agent didn't describe");
        let mut undescribed = ended(TaskKind::Command, None, TaskOutcome::Finished);
        undescribed.task.command = Some("cargo test\n  --workspace".into());
        assert_eq!(said(&undescribed), ("Run cargo test".to_string(), "Finished"), "what it ran, on one line");
        let watch = ended(TaskKind::Monitor, Some("Watch the run for failures"), TaskOutcome::Unknown);
        let unknown = ("Watch the run for failures".to_string(), "Ended");
        assert_eq!(said(&watch), unknown, "an outcome this build doesn't know");
    }

    #[test]
    fn the_line_of_an_mcp_tools_task_has_the_persons_name_for_the_server() {
        let northwind = protocol::model::ToolServer {
            name: protocol::model::ToolServerName::stored("Linear (Northwind)".into()),
            ..protocol::fixtures::tool_server("t")
        };
        let mut held = client_core::records::HubRecords::default();
        held.apply_list(protocol::fixtures::chat_with_tool_servers(vec![northwind]));
        held.apply_workspaces(
            protocol::client::chat_lists::WorkspaceIndex {
                workspaces: vec![protocol::fixtures::workspace_row("w").into()],
            }
            .into(),
        );
        let mut task = ended(TaskKind::Command, Some("Linear_Northwind/export_issues"), TaskOutcome::Finished);
        task.task.tool = Some(TaskTool { server: "Linear_Northwind".into(), tool: "export_issues".into() });

        assert_eq!(
            words(&task, &held.snapshot().tool_server_names(&protocol::fixtures::open_chat("s"))).1.into_words(),
            "Linear (Northwind): Export issues"
        );
    }

    /// The agent describes a wait by its tool's name, and hears only that its tool answered, so its line says what the
    /// hub keeps of it.
    #[test]
    fn a_waits_line_says_what_it_waited_on_and_why_it_ended_from_the_hubs_record() {
        let mut wait = protocol::fixtures::pull_request_wait("w1");
        let mut task = ended(TaskKind::Wait, Some("roundhouse/wait_for_pull_requests"), TaskOutcome::Finished);
        let words = |task: &EndedTask| super::words(task, &ToolServerNames::default());
        assert_eq!(words(&task).1.into_words(), "Waited on a pull request", "without the hub's record");

        wait.ended = Some(FollowEnded { at_ms: 2, how: FollowEnd::ChecksFailed });
        task.wait = Some(EndedWait::from(&wait));
        let (_, title, how) = words(&task);
        assert_eq!((title.into_words().as_str(), how), ("Waited on #7 for required checks", "A check failed"));

        wait.ended = None;
        task.wait = Some(EndedWait::from(&wait));
        assert_eq!(words(&task).2, "Finished", "a record that doesn't say how it ended");
    }
}
