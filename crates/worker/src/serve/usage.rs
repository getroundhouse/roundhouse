use std::sync::{Arc, Weak};

use agents::{AgentProcess, CliProcess};
use parking_lot::Mutex;
use process::ProcessRecord;
use protocol::model::RunId;
use telemetry_sdk::{ProcessRole, ProcessSample};

use super::State;

pub(super) fn observe(state: &Arc<State>) {
    let worker = Arc::downgrade(state);
    let record = ProcessRecord::capture(std::process::id());
    ProcessSample::observe(move || worker.upgrade().map_or_else(Vec::new, |state| readings(&state, &record)));
}

/// Take launch records under the lock, then let the SDK's collection thread do the OS reads.
/// A reading from a CLI replaced in the meantime still belongs to its own launch.
fn readings(state: &State, worker: &ProcessRecord) -> Vec<ProcessSample> {
    let agents = state.agents.clis();
    sample(ProcessRole::Worker, worker)
        .into_iter()
        .chain(
            agents
                .into_iter()
                .filter_map(|(run, cli)| sample(ProcessRole::Agent { run: run.get(), cli: cli.number }, &cli.record)),
        )
        .collect()
}

fn sample(role: ProcessRole, process: &ProcessRecord) -> Option<ProcessSample> {
    let usage = process.usage()?;
    let cpu = usage.cpu.map(|cpu| (cpu.user, cpu.system));
    let resident_bytes = usage.resident_bytes;
    (cpu.is_some() || resident_bytes.is_some()).then_some(ProcessSample { role, pid: process.pid, resident_bytes, cpu })
}

/// Each agent the worker has started, for as long as it runs.
#[derive(Default)]
pub(super) struct RunningAgents(Mutex<Vec<(RunId, Weak<dyn AgentProcess>)>>);

impl RunningAgents {
    pub(super) fn started(&self, run: RunId, process: &Arc<dyn AgentProcess>) {
        let mut agents = self.0.lock();
        agents.retain(|(_, process)| process.upgrade().is_some_and(|process| !process.is_gone()));
        agents.push((run, Arc::downgrade(process)));
    }

    fn clis(&self) -> Vec<(RunId, CliProcess)> {
        let agents = self.0.lock();
        let live = |process: &Weak<dyn AgentProcess>| process.upgrade().filter(|process| !process.is_gone())?.cli();
        agents.iter().filter_map(|(run, process)| Some((*run, live(process)?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use agents::testing::Process;
    use tokio::sync::watch;

    use super::*;
    use crate::serve::tests::config;

    #[tokio::test]
    async fn the_worker_reports_itself_and_only_live_agent_launches() {
        let dir = tempfile::tempdir().unwrap();
        let state = State::new(config(dir.path()), watch::channel(None).1);
        let pid = std::process::id();
        let record = ProcessRecord::capture(pid);
        let add = |run, record| {
            let process: Arc<dyn AgentProcess> = Arc::new(Process::with_cli(CliProcess { record, number: 2 }));
            state.agents.started(RunId::new(run), &process);
            process
        };
        let idle = readings(&state, &record);
        let live = add(7, record.clone());
        let _reused = add(8, ProcessRecord { pid, started: "earlier".into() });

        let active = readings(&state, &record);
        live.stop().await;
        let after = readings(&state, &record);

        for samples in [&idle, &after] {
            let [own] = samples.as_slice() else { panic!("expected only the worker") };
            assert_eq!(own.role, ProcessRole::Worker);
        }
        let [own, agent] = active.as_slice() else { panic!("expected the worker and one live agent") };
        assert_eq!(own.role, ProcessRole::Worker);
        assert_eq!(agent.role, ProcessRole::Agent { run: 7, cli: 2 });
        for reading in idle.iter().chain(&active).chain(&after) {
            assert_eq!(reading.pid, pid);
            assert!(reading.resident_bytes.is_some_and(|bytes| bytes > 0));
            assert!(reading.cpu.is_some());
        }
    }
}
