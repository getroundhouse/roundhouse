//! How clients turn one file's patch into code, including the folded lines read from its base.

pub mod feed;
pub mod layout;
mod opened;
mod shown;
mod sides;

pub use opened::Opened;
pub use shown::{Comparison, Host, Shown};
pub use sides::Versions;
