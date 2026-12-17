use std::sync::Arc;

use rusqlite::functions::FunctionFlags;
use tokio::sync::Notify;

use super::WAIT;
use crate::hub::Hub;

pub(in crate::server) async fn hold_writer(hub: &Hub) -> (std::sync::mpsc::Sender<()>, tokio::task::JoinHandle<()>) {
    let (locked, ready) = tokio::sync::oneshot::channel();
    let (release, held) = std::sync::mpsc::channel();
    let store = hub.store().clone();
    let writer = tokio::task::spawn_blocking(move || {
        let _lock = store.holding_writes();
        locked.send(()).unwrap();
        held.recv_timeout(WAIT).unwrap();
    });
    tokio::time::timeout(WAIT, ready).await.unwrap().unwrap();
    (release, writer)
}

pub(in crate::server) fn pause_edit(hub: &Hub, target: &str) -> (Arc<Notify>, std::sync::mpsc::Sender<()>) {
    let start = Arc::new(Notify::new());
    let entered = start.clone();
    let (release, held) = std::sync::mpsc::channel();
    {
        let writer = hub.store().holding_writes();
        writer
            .create_scalar_function("pause_edit", 0, FunctionFlags::SQLITE_INNOCUOUS, move |_| {
                entered.notify_one();
                held.recv_timeout(WAIT).unwrap();
                Ok(0)
            })
            .unwrap();
        writer
            .execute_batch(&format!(
                "CREATE TEMP TRIGGER pause BEFORE UPDATE OF {target} BEGIN SELECT pause_edit(); END"
            ))
            .unwrap();
    }
    (start, release)
}
