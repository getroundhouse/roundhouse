use protocol::event::{AgentTask, TaskKind};

use crate::folds::{Fold, Folds};
use crate::item_key::ItemKey;
use crate::transcript::FollowStatus;

/// With more, a group with several is gathered into one line. Four is as many as read at a glance under the working
/// line.
pub(crate) const ROOM: usize = 4;

// Derive the order and the bound from the same list so a new kind can't disappear when the list folds.
macro_rules! work_groups {
    (Tasks($($kind:ident),+), $($other:ident),+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum TaskGroup { $($kind),+ }

        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub(crate) enum Group { Tasks(TaskGroup), $($other),+ }

        impl Group {
            pub(super) const ALL: &[Self] = &[$(Self::Tasks(TaskGroup::$kind)),+, $(Self::$other),+];
        }
    };
}

work_groups!(Tasks(Subagents, Commands, Monitors), Follows);

const _: () = assert!(Group::ALL.len() <= ROOM);

impl TaskGroup {
    /// `None` for a wait on the pull request, whose line is drawn from the hub's record of the wait.
    fn of(task: &AgentTask) -> Option<Self> {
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
}

impl Group {
    pub(crate) fn key(self) -> ItemKey {
        ItemKey::Tasks(self)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Tasks(kind) => kind.name(),
            Self::Follows => "follows",
        }
    }
}

/// The only items admitted under the working line. A stack is one follow, however many PRs it watches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    Task(TaskGroup, AgentTask),
    Follow(FollowStatus),
}

impl Work {
    pub(crate) fn task(task: &AgentTask) -> Option<Self> {
        Some(Self::Task(TaskGroup::of(task)?, task.clone()))
    }

    pub(crate) fn group(&self) -> Group {
        match self {
            Self::Task(kind, _) => Group::Tasks(*kind),
            Self::Follow(_) => Group::Follows,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Line<T> {
    One(T),
    Several { group: Group, items: Vec<T>, open: bool },
}

/// Expansion doesn't change which groups fit. Each header owns its items in their original order.
pub(crate) fn work_lines<T: Copy>(listed: Vec<(Group, T)>, is_open: impl Fn(Group) -> bool) -> Vec<Line<T>> {
    if listed.len() <= ROOM {
        return listed.into_iter().map(|(_, item)| Line::One(item)).collect();
    }
    let mut lines = Vec::new();
    for &group in Group::ALL {
        let items: Vec<_> = listed.iter().filter(|(of, _)| *of == group).map(|(_, item)| *item).collect();
        match items.as_slice() {
            [] => {}
            [only] => lines.push(Line::One(*only)),
            _ => lines.push(Line::Several { group, items, open: is_open(group) }),
        }
    }
    lines
}

/// Forget a group as soon as it no longer has a header, even when another kind of work ended.
pub(crate) fn forget_gone(work: &[Work], folds: &mut Folds) {
    for &group in Group::ALL {
        if work.len() <= ROOM || work.iter().filter(|item| item.group() == group).nth(1).is_none() {
            folds.forget(&group.key(), Fold::Tasks);
        }
    }
}
