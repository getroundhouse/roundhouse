#[cfg(test)]
mod tests;

mod comment_rows;
pub use comment_rows::Commented;
pub(super) use comment_rows::{CommentColumns, comment_from_row, comments_on};
