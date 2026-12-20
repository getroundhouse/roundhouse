#[cfg(test)]
use protocol::model::PromptLine;

#[cfg(test)]
use super::{Kind, Line, PromptSender};

#[cfg(test)]
mod tests;

mod prompt_rows;

pub(super) use prompt_rows::{Rows, draw};
#[cfg(test)]
use prompt_rows::{changed, label};
