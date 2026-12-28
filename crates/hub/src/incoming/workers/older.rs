use std::collections::HashMap;

use connection_iroh::Connection;
use parking_lot::Mutex;
use protocol::model::InstanceId;
use tokio::sync::watch;

/// Workers from before Worker 7 that an earlier hub left. This hub can't use one, but its dialing shows that it's
/// running, so its provider can be asked to end it. It's kept connected until then, so it doesn't dial again.
#[derive(Default)]
pub(super) struct Older {
    dialed: Mutex<HashMap<InstanceId, Connection>>,
    changed: watch::Sender<()>,
}

impl Older {
    pub(super) fn arrive(&self, instance_id: InstanceId, connection: Connection) {
        self.dialed.lock().insert(instance_id, connection);
        self.changed.send_replace(());
    }

    pub(super) async fn dialed(&self, instance_id: &InstanceId) -> Connection {
        let mut changed = self.changed.subscribe();
        loop {
            if let Some(connection) = self.dialed.lock().remove(instance_id) {
                return connection;
            }
            if changed.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}
