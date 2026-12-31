//! Opening the hub's database, which first updates it for this version, and settling what the last hub left in it.

use std::error::Error;
use std::sync::Arc;

use protocol::client::error_chain;
use protocol::client::startup::{Startup, StartupFailure};
use protocol::paths::Paths;
use tracing::warn;

use crate::error::HubError;
use crate::hub::LeftAtWork;
use crate::incoming::Endpoints;
use crate::store::{Preferences, RecordedInstance, Store, StoreError, paired_before};

pub(super) struct Opened {
    pub(super) store: Arc<Store>,
    pub(super) unfinished: LeftHalfDone,
    pub(super) left_at_work: LeftAtWork,
    pub(super) settings: Preferences,
}

/// The clients that are waiting hear why if `starting` fails.
pub(super) async fn or_say_why<T>(
    endpoints: &Endpoints,
    starting: impl Future<Output = Result<T, HubError>>,
) -> Result<T, HubError> {
    let started = starting.await;
    if let Err(error) = &started {
        endpoints.say_failed(why(error)).await;
    }
    started
}

/// The clients that are waiting hear how far the update has got.
pub(super) async fn open_while_telling(paths: &Paths, endpoints: &Arc<Endpoints>) -> Result<Opened, HubError> {
    let listening = async {
        let database = paths.database.clone();
        if tokio::task::spawn_blocking(move || paired_before(&database)).await.unwrap_or(false) {
            endpoints.listen_for_devices_early().await;
        }
    };
    let (paths, telling) = (paths.clone(), endpoints.clone());
    let opening = tokio::task::spawn_blocking(move || {
        open(&paths, &mut |percent| telling.say(Startup::UpdatingDatabase { percent }))
    });
    let (opened, ()) = tokio::join!(opening, listening);
    opened.map_err(|e| HubError::io("opening the database", std::io::Error::other(e)))?
}

pub(super) struct LeftHalfDone {
    /// Destroyed before anything new is made.
    pub(super) instances: Vec<RecordedInstance>,
}

/// Settle work only the previous hub could finish before reconnecting workers or serving clients.
pub(super) fn recover(store: &Store) -> Result<LeftHalfDone, StoreError> {
    end_unfinished_commands(store)?;
    store.end_waiting_github_sign_ins()?;
    for workspace in store.take_unfinished_workspaces()? {
        warn!(
            name: "workspace.half_made_discarded",
            workspace_id = %workspace.id,
            "Discarding a workspace left half-made by the last run"
        );
    }
    Ok(LeftHalfDone { instances: store.take_unfinished_instances()? })
}

/// The previous hub was the only one watching them. One an agent asks about again goes on from here.
fn end_unfinished_commands(store: &Store) -> Result<(), StoreError> {
    for (id, ended) in store.ends_of_unfinished_commands()? {
        store.record_command(&mut crate::store::Schedule::new(id), &ended)?;
    }
    Ok(())
}

fn open(paths: &Paths, tell: &mut dyn FnMut(u8)) -> Result<Opened, HubError> {
    let store = open_store(paths, tell)?;
    let unfinished = recover(&store).map_err(HubError::Recover)?;
    let left_at_work = LeftAtWork::read(&store).map_err(HubError::Recover)?;
    let settings = store.preferences().map_err(HubError::OpenDatabase)?;
    Ok(Opened { store, unfinished, left_at_work, settings })
}

fn open_store(paths: &Paths, tell: &mut dyn FnMut(u8)) -> Result<Arc<Store>, HubError> {
    // Made here so it has its mode before SQLite opens it, which gives its -wal and -shm files the same one.
    private_files::file_options()
        .create(true)
        .append(true)
        .open(&paths.database)
        .map_err(|e| HubError::io(format!("creating {}", paths.database.display()), e))?;
    let store = Store::open_telling(&paths.database, &paths.backups_dir, tell).map_err(HubError::OpenDatabase)?;
    Ok(Arc::new(store))
}

fn why(error: &HubError) -> StartupFailure {
    match error {
        HubError::OpenDatabase(StoreError::TooOld { release, .. }) => {
            StartupFailure::TooOld { release: (*release).to_owned() }
        }
        HubError::OpenDatabase(StoreError::TooNew { .. }) => StartupFailure::TooNew,
        _ if disk_full(error) => StartupFailure::DiskFull,
        HubError::AlreadyRunning(_) | HubError::OpenDatabase(_) | HubError::Recover(_) | HubError::Io { .. } => {
            StartupFailure::Other(error_chain(error))
        }
    }
}

/// Whether SQLite or the copy made before an update ran out of space.
fn disk_full(error: &HubError) -> bool {
    let causes = std::iter::successors(Some(error as &(dyn Error + 'static)), |error| (*error).source());
    causes.into_iter().any(|cause| {
        let sqlite = cause.downcast_ref::<rusqlite::Error>().and_then(rusqlite::Error::sqlite_error_code);
        let io = cause.downcast_ref::<std::io::Error>().map(std::io::Error::kind);
        sqlite == Some(rusqlite::ErrorCode::DiskFull)
            || matches!(io, Some(std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::BackupError;

    #[test]
    fn a_full_disk_is_named_whether_sqlite_or_the_copy_ran_out() {
        let full = || std::io::Error::from(std::io::ErrorKind::StorageFull);
        let copying = StoreError::Backup { dir: "backups".into(), source: BackupError::io("copying", full()) };
        let sqlite = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), None);
        for error in [
            HubError::OpenDatabase(copying),
            HubError::OpenDatabase(sqlite.into()),
            HubError::io("creating hub.db", full()),
        ] {
            assert_eq!(why(&error), StartupFailure::DiskFull, "{error:?}");
        }
        let denied = HubError::io("creating hub.db", std::io::ErrorKind::PermissionDenied.into());
        assert_eq!(why(&denied), StartupFailure::Other("creating hub.db: permission denied".into()));
    }
}
