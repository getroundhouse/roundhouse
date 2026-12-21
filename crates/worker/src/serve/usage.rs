use std::sync::Arc;

use process::ProcessRecord;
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
    let agents: Vec<_> = state
        .agents
        .lock()
        .values()
        .filter(|agent| !agent.process.is_gone())
        .filter_map(|agent| Some((agent.run, agent.process.cli()?)))
        .collect();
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

#[cfg(test)]
mod tests {
    use agents::testing::Process;
    use agents::{AgentProcess as _, CliProcess};
    use protocol::model::RunId;

    use super::*;
    use crate::serve::tests::config;
    use crate::serve::{RunningAgent, Worker};

    #[tokio::test]
    async fn the_worker_reports_itself_and_only_live_agent_launches() {
        let dir = tempfile::tempdir().unwrap();
        let worker = Worker::new(config(dir.path()));
        let pid = std::process::id();
        let record = ProcessRecord::capture(pid);
        let add = |session: &str, run, record| {
            let process = Arc::new(Process::with_cli(CliProcess { record, number: 2 }));
            let agent = RunningAgent::new(process.clone(), RunId::new(run), Arc::default(), None);
            worker.state.agents.lock().insert(session.into(), agent);
            process
        };
        let idle = readings(&worker.state, &record);
        let live = add("live", 7, record.clone());
        add("reused", 8, ProcessRecord { pid, started: "earlier".into() });

        let active = readings(&worker.state, &record);
        live.stop().await;
        let after = readings(&worker.state, &record);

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
