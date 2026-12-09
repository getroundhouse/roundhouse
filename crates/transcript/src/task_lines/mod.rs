#[cfg(test)]
use protocol::event::{AgentTask, TaskKind};

#[cfg(test)]
use crate::folds::{Fold, Folds};

#[cfg(test)]
mod tests;

mod groups;
#[cfg(test)]
pub(crate) use groups::ROOM;
pub(crate) use groups::{TaskGroup, TaskLine, forget_gone, task_lines};
