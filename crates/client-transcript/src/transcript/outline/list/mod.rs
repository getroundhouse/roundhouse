#[cfg(test)]
use protocol::model::PromptLine;

mod layout;

#[cfg(test)]
mod tests;

mod prompt_rows;

pub(super) use layout::draw;
#[cfg(test)]
use prompt_rows::label;
