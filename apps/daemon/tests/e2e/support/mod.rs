#![cfg(test)]

pub(crate) use approvals::{approve_plan, pending_approval, wait_for_approval};
pub(crate) use feed::{next_notice, next_notice_of, workspace_of};
pub(crate) use gate::Gate;
pub(crate) use logs::log_events;
#[cfg(unix)]
pub(crate) use logs::{hub_logged, worker_logged};
pub(crate) use observed::{Observing, at_the_hub, branches_once, known};
pub(crate) use processes::is_alive;
#[cfg(unix)]
pub(crate) use processes::{a_sleep_unique_to_this_run, parent_of, signal, terminate, wait_for_pid};
#[cfg(unix)]
pub(crate) use stand_ins::fake_agent;
pub(crate) use stand_ins::{daemon, test_worker};

mod approvals;
pub(crate) mod calls;
mod closing;
mod feed;
mod follower;
mod gate;
pub(crate) mod gh;
pub(crate) mod github;
pub(crate) use closing::CloseBeforeReply;
mod logs;
mod observed;
mod ports;
mod processes;
#[cfg(unix)]
mod raw;
mod stand_ins;
#[cfg(unix)]
pub(crate) use raw::{RawConnection, changes_in, following, read_frames};

mod test_daemon;
pub(crate) use follower::Follower;
pub(crate) use test_daemon::{
    TIMEOUT, TestDaemon, assert_gapless, assistant_text, commit_settings, git, in_mode, patient_with_workers, read_all,
    session_records, started_pid, wait_for_pull_request_looked_for, wait_for_setup, wait_for_status, wait_for_turn_end,
    wait_until, workspace,
};
#[cfg(unix)]
pub(crate) use test_daemon::{latest_started_pid, wait_for_turn_end_while_progressing};
