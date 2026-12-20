//! `../fixtures/claude.jsonl` was captured with the adapter's own flags by `tools/smoke/capture_claude_fixture.py`.
//! Rerun that after a CLI upgrade.

#![cfg(test)]

mod denials;
mod full_access;
mod mcp_task;
mod modes;

mod normalization;

pub(super) use mcp_task::own_turns;
pub(super) use normalization::{blocks, events};
