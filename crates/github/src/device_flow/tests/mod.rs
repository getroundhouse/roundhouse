//! Pacing is tested on tokio's paused clock, and GitHub's answers apart from it against a stand-in, since a paused
//! clock moves on while a request to the stand-in waits, and can reach the end of [`ASK_WITHIN`] first.

use super::*;

mod answers;
mod pacing;
