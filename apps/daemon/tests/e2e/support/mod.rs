#![cfg(test)]

pub(crate) use approvals::{answer_approval, approve_plan, pending_approval, wait_for_approval};
pub(crate) use gate::Gate;
pub(crate) use logs::log_events;
#[cfg(unix)]
pub(crate) use logs::{hub_logged, worker_logged};
pub(crate) use observed::{at_the_hub, branches_once, hub_servers, known, reply_at, writing};
pub(crate) use processes::is_alive;
#[cfg(unix)]
pub(crate) use processes::{a_sleep_unique_to_this_run, parent_of, signal, terminate, wait_for_pid};
#[cfg(unix)]
pub(crate) use stand_ins::fake_agent;
pub(crate) use stand_ins::{daemon, test_worker};

mod approvals;
pub(crate) mod calls;
mod closing;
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
pub(crate) use raw::RawConnection;

mod test_daemon;
#[cfg(unix)]
pub(crate) use test_daemon::latest_started_pid;
pub(crate) use test_daemon::{
    TIMEOUT, TestDaemon, assert_gapless, assistant_text, commit_settings, git, patient_with_workers, prompt_and_wait,
    related_records, started_pid, wait_for_background, wait_for_pull_request_looked_for, wait_for_setup,
    wait_for_status, wait_until, workspace,
};
