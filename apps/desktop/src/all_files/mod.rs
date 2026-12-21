//! A folder git ignores whole, such as `target`, is read only when it's opened, since it can hold hundreds of thousands
//! of files.

mod drawing;
mod listed;

mod browser;
pub use browser::{AllFiles, AllFilesEvent};
