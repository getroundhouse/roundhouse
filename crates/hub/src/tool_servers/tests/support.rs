use std::path::{Path, PathBuf};
use std::sync::Arc;

use protocol::client::project_tool_servers::ProjectToolServerAdd;
use protocol::client::tool_server_checks::ToolServerToCheck;
use protocol::client::tool_servers::{ToolServerAdd, ToolServerEdit};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{ToolServerAuthGiven, ToolServerId, ToolServerKey};

use super::super::{Kept, Saving, ToolServerChange, ToolServers, When};
use crate::store::Store;
use crate::store::tests::open_in;

pub(super) fn servers_in(dir: &Path) -> (ToolServers, Arc<Store>) {
    let store = Arc::new(open_in(dir));
    (ToolServers::new(store.clone(), dir), store)
}

pub(crate) fn with_key(id: &str, name: &str, key: &str) -> ToolServerAdd {
    let auth = ToolServerAuthGiven::Key { header: "Authorization".into(), key: ToolServerKey::new(key) };
    ToolServerAdd { auth, ..with_neither(id, name) }
}

pub(super) fn with_neither(id: &str, name: &str) -> ToolServerAdd {
    let url = "https://mcp.example.com/mcp".into();
    ToolServerAdd { id: id.into(), name: name.into(), url, auth: ToolServerAuthGiven::Neither }
}

/// Adds `add` to `project` alone, as a save of it does that asks its server nothing.
pub(crate) fn add_to_project(
    servers: &ToolServers,
    project: &str,
    add: ToolServerAdd,
) -> Result<ToolServerChange, ApiError> {
    let of = ToolServerToCheck::AddToProject(ProjectToolServerAdd { project: project.into(), add });
    let saving = servers.save_or_ask(&of, When::Anyway, || true)?;
    let Saving::Done(Kept::Saved(change)) = saving else { panic!("{saving:?}") };
    Ok(change)
}

pub(crate) fn edit(id: &str) -> ToolServerEdit {
    ToolServerEdit { id: id.into(), name: None, url: None, auth: None, saved_anyway: false }
}

pub(crate) fn named(id: &str, name: &str) -> ToolServerEdit {
    ToolServerEdit { name: Some(name.into()), ..edit(id) }
}

pub(super) fn stop_writing_rows(store: &Store) {
    let stop = "CREATE TEMP TRIGGER stopped BEFORE UPDATE ON tool_servers BEGIN SELECT RAISE(ABORT, 'stopped'); END";
    store.holding_writes().execute_batch(stop).unwrap();
}

pub(super) fn sent(servers: &ToolServers) -> Vec<(String, Option<String>)> {
    let set = servers.sent().borrow().set();
    let carried = |server: protocol::worker::ProxiedServer| {
        let header = server.header.map(|header| format!("{}: {}", header.name.as_str(), header.value.as_str()));
        (server.id.to_string(), header)
    };
    set.servers.into_iter().map(carried).collect()
}

pub(super) fn refused<T: std::fmt::Debug>(done: Result<T, ApiError>) -> ErrorCode {
    done.unwrap_err().code
}

pub(super) fn files_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir.join("tool-servers")) else { return Vec::new() };
    let mut files: Vec<String> = entries.map(|entry| std::fs::read_to_string(entry.unwrap().path()).unwrap()).collect();
    files.sort();
    files
}

pub(super) fn path(dir: &Path, store: &Store, id: &ToolServerId) -> PathBuf {
    let file = store.tool_server(id).unwrap().unwrap().1.unwrap();
    dir.join("tool-servers").join(file.as_str())
}

pub(super) fn holding(dir: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(holding(&path, text));
        } else if std::fs::read(&path).unwrap().windows(text.len()).any(|bytes| bytes == text.as_bytes()) {
            found.push(path.parent().unwrap().file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    found
}

pub(super) const KEY_FILE: &str = r#"{"format":"key","key":"Bearer made-up"}"#;
