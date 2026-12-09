use protocol::event::{AgentTask, TaskKind};

use crate::folds::{Fold, Folds};
use crate::item_key::ItemKey;

/// With more, a group with several is gathered into one line. Four is as many as read at a glance under the working
/// line.
pub(crate) const ROOM: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TaskGroup {
    Subagents,
    Commands,
    Monitors,
}

impl TaskGroup {
    pub(super) const ALL: [TaskGroup; 3] = [TaskGroup::Subagents, TaskGroup::Commands, TaskGroup::Monitors];

    /// `None` for a wait on the pull request, whose line is drawn from the hub's record of the wait.
    pub(super) fn of(task: &AgentTask) -> Option<Self> {
        match task.kind {
            TaskKind::Subagent => Some(TaskGroup::Subagents),
            TaskKind::Command => Some(TaskGroup::Commands),
            TaskKind::Monitor => Some(TaskGroup::Monitors),
            TaskKind::Wait => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            TaskGroup::Subagents => "subagents",
            TaskGroup::Commands => "commands",
            TaskGroup::Monitors => "monitors",
        }
    }

    /// When the agent didn't say what it's for.
    pub(crate) fn one(self) -> &'static str {
        match self {
            TaskGroup::Subagents => "A subagent",
            TaskGroup::Commands => "A command",
            TaskGroup::Monitors => "A monitor",
        }
    }

    pub(crate) fn key(self) -> ItemKey {
        ItemKey::Tasks(self)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum TaskLine<'a> {
    /// A task on a line by itself.
    Task(TaskGroup, &'a AgentTask),
    /// In the order the agent started them.
    Several { group: TaskGroup, tasks: Vec<&'a AgentTask>, open: bool },
    /// Under the group's line.
    Under(TaskGroup, &'a AgentTask),
}

/// Up to [`ROOM`] of them have a line each. More are listed by group, and a group with several is one line, with its
/// tasks' own lines under it while `folds` has it open.
pub(crate) fn task_lines<'a>(tasks: &'a [AgentTask], folds: &Folds) -> Vec<TaskLine<'a>> {
    let listed = with_lines(tasks);
    if listed.len() <= ROOM {
        return listed.into_iter().map(|(group, task)| TaskLine::Task(group, task)).collect();
    }
    let mut lines = Vec::new();
    for group in TaskGroup::ALL {
        let of_it = of_group(&listed, group);
        match of_it.as_slice() {
            [] => {}
            [only] => lines.push(TaskLine::Task(group, only)),
            _ => {
                let open = folds.is_open(&group.key(), Fold::Tasks);
                let under: Vec<_> = of_it.iter().filter(|_| open).map(|task| TaskLine::Under(group, task)).collect();
                lines.push(TaskLine::Several { group, tasks: of_it, open });
                lines.extend(under);
            }
        }
    }
    lines
}

/// Forgets whether each group's line was open once it's gone, so a line that comes back, such as for the next lot of
/// subagents, starts closed.
pub(crate) fn forget_gone(tasks: &[AgentTask], folds: &mut Folds) {
    let listed = with_lines(tasks);
    for group in TaskGroup::ALL {
        if listed.len() <= ROOM || of_group(&listed, group).len() < 2 {
            folds.forget(&group.key(), Fold::Tasks);
        }
    }
}

fn with_lines(tasks: &[AgentTask]) -> Vec<(TaskGroup, &AgentTask)> {
    tasks.iter().filter_map(|task| Some((TaskGroup::of(task)?, task))).collect()
}

fn of_group<'a>(listed: &[(TaskGroup, &'a AgentTask)], group: TaskGroup) -> Vec<&'a AgentTask> {
    listed.iter().filter(|(of, _)| *of == group).map(|(_, task)| *task).collect()
}
