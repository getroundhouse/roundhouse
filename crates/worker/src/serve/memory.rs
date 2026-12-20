use std::sync::Arc;

use telemetry_sdk::AgentMemory;

use super::State;

pub(super) fn observe(state: &Arc<State>) {
    let worker = Arc::downgrade(state);
    AgentMemory::observe(move || worker.upgrade().map_or_else(Vec::new, |state| readings(&state)));
}

/// Take launch records under the lock, then let the SDK's collection thread do the OS reads.
/// A reading from a CLI replaced in the meantime still belongs to its own launch.
fn readings(state: &State) -> Vec<AgentMemory> {
    let processes: Vec<_> = state
        .agents
        .lock()
        .values()
        .filter(|agent| !agent.process.is_gone())
        .filter_map(|agent| Some((agent.run, agent.process.cli()?)))
        .collect();
    processes
        .into_iter()
        .filter_map(|(run, cli)| {
            let resident_bytes = cli.record.usage()?.resident_bytes?;
            Some(AgentMemory { run: run.get(), cli: cli.number, pid: cli.record.pid, resident_bytes })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use agents::testing::Process;
    use agents::{AgentProcess as _, CliProcess};
    use process::ProcessRecord;
    use protocol::model::RunId;

    use super::*;
    use crate::serve::tests::config;
    use crate::serve::{RunningAgent, Worker};

    #[tokio::test]
    async fn an_exited_agent_and_a_reused_pid_supply_no_memory_reading() {
        let dir = tempfile::tempdir().unwrap();
        let worker = Worker::new(config(dir.path()));
        let pid = std::process::id();
        let add = |session: &str, run, record| {
            let process = Arc::new(Process::with_cli(CliProcess { record, number: 2 }));
            let agent = RunningAgent::new(process.clone(), RunId::new(run), Arc::default(), None);
            worker.state.agents.lock().insert(session.into(), agent);
            process
        };
        let live = add("live", 7, ProcessRecord::capture(pid));
        add("reused", 8, ProcessRecord { pid, started: "earlier".into() });

        let active = readings(&worker.state);
        live.stop().await;

        let [reading] = active.as_slice() else { panic!("expected one live agent") };
        assert_eq!((reading.run, reading.cli, reading.pid), (7, 2, pid));
        assert!(reading.resident_bytes > 0);
        assert!(readings(&worker.state).is_empty());
    }
}
