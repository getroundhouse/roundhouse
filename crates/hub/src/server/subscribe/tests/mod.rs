//! These tests run on connections served as one on the hub's socket is, with a stand-in for `w`'s worker, which has the
//! terminal `t` open, and runs the agent of the session `s`.

mod every_kind;
mod falling_behind;
mod github;
mod given;
mod observations;
mod proposals;
mod revisions;
mod rules;
mod terminals;
mod worker_builds;
mod workspace_github;
