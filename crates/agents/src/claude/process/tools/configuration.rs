use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::io::Write as _;
use std::path::Path;

use serde_json::{Map, Value, json};
use tracing::warn;

use crate::ToolServers;

/// With it set, a tool that waits, such as on a pull request, can answer with an MCP task, and the turn can end while
/// it waits. `docs/reference/claude-cli.md` has what it changes for the hub's servers.
pub(in super::super) const TAKES_TASKS: &str = "CLAUDE_AUTO_BACKGROUND_TASKS";

/// `None` if the file can't be written, and the agent goes without its tool servers.
pub(in super::super) fn args(tools: &ToolServers) -> Option<[OsString; 2]> {
    match write(tools) {
        Ok(()) => Some(["--mcp-config".into(), tools.config.clone().into_os_string()]),
        Err(e) => {
            warn!(
                name: "claude.tools_unwritten",
                path = %tools.config.display(),
                error = %e,
                "An agent goes without its worker's tool servers, since the file that names them couldn't be written"
            );
            None
        }
    }
}

/// The same at each launch, as long as the worker has its port again, so a resumed agent keeps its tasks.
fn write(tools: &ToolServers) -> io::Result<()> {
    let headers = json!({ "Authorization": tools.authorization() });
    let server =
        |(name, url): (&str, &str)| (name.to_owned(), json!({ "type": "http", "url": url, "headers": headers }));
    let servers: Map<String, Value> = tools.named().map(server).collect();
    let config = json!({ "mcpServers": servers });
    if let Some(dir) = tools.config.parent() {
        std::fs::create_dir_all(dir)?;
    }
    open_for_its_user(&tools.config)?.write_all(&serde_json::to_vec(&config)?)
}

/// Made anew and private to its user, since one left from before may have been readable by others, or opened by
/// something before it held the token, which would read it once it's written.
fn open_for_its_user(path: &Path) -> io::Result<File> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        Ok(()) | Err(_) => {}
    }
    private_files::file_options().write(true).create_new(true).open(path)
}

pub(in super::super) fn forget(config: &Path) {
    match std::fs::remove_file(config) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            warn!(
                name: "claude.tools_unremoved",
                path = %config.display(),
                error = %e,
                "Couldn't remove a file that holds an agent's token"
            );
        }
        Ok(()) | Err(_) => {}
    }
}
