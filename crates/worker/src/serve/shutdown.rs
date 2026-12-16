use std::sync::atomic::Ordering;

use tokio::task::JoinSet;

use super::Worker;
use super::connection::Closing;
use super::scripts::stop_setup_script;

impl Worker {
    pub(super) async fn stop(&self, last: Option<Closing>) {
        let state = &self.state;
        // A CLI can wait for the hub's tool list while its start holds the lock below.
        state.asks.close();
        {
            // Wait for any start in flight so its agent is on the list below.
            let _no_more_starts = state.start_lock.lock().await;
            state.shutting_down.store(true, Ordering::SeqCst);
        }
        state.stopping.send_replace(true);
        state.watches.lock().stop_all();
        stop_setup_script(state);
        let agents: Vec<_> = state.agents.lock().values().map(|agent| agent.process.clone()).collect();
        let mut stops = JoinSet::new();
        for agent in agents {
            stops.spawn(async move { agent.stop().await });
        }
        tokio::join!(stops.join_all(), state.terminals.stop_all());
        // Let agents close their connections first so the next worker can listen on the same port.
        state.tools.stop().await;
        let mut forwarders = std::mem::take(&mut *self.forwarders.lock().await);
        while forwarders.join_next().await.is_some() {}
        // Nothing the worker started can still be reading its git settings.
        if state.config.refused.is_none() {
            state.git_environment.remove();
        }
        state.outbox.detach().await;
        if let Some(last) = last {
            last.finish().await;
        }
    }
}
