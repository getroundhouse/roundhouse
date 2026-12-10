//! In-memory stand-in worker running over `hub::WorkerLink::in_memory`: serves worktree files/diffs, Ghostty
//! terminals, workspace preparation, and scripted agents through the real hub's `read_frames` pipeline.

mod dispatch;
mod files;
mod terminals;
mod worker_reads;
mod worktree_texts;

pub use dispatch::WorkerHandle;
pub(crate) use dispatch::{WorkerConfig, spawn_worker};
pub(crate) use files::{WorktreeFilesState, summary_of_diff};
pub use terminals::TerminalShows;
pub use worker_reads::WorkerReads;
pub use worktree_texts::WorktreeTexts;
