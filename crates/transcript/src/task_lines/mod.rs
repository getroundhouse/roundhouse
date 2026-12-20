#[cfg(test)]
use protocol::event::{AgentTask, TaskKind};

#[cfg(test)]
use crate::folds::{Fold, Folds};

#[cfg(test)]
mod tests;

mod groups;
pub(crate) use groups::{Group, Line, TaskGroup, Work, forget_gone, work_lines};
