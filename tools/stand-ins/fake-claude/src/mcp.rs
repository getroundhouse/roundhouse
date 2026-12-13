//! Reaches the MCP servers `--mcp-config` names as the real CLI does. `crates/worker/tests/serve/main.rs` writes the
//! same request by hand, so a change to what the real CLI sends goes in both.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::settings::flag;
use crate::turn::Turn;
use crate::{Config, Out, background};

const SERVER: &str = "roundhouse";

const VERSION: &str = "2026-07-28";

const TASKS: &str = "io.modelcontextprotocol/tasks";

const TAKES_TASKS: &str = "CLAUDE_AUTO_BACKGROUND_TASKS";

/// The real CLI's bounds on how often it asks after a task, and its default.
const POLL_BOUNDS_MS: (u64, u64) = (250, 30_000);
const POLL_DEFAULT_MS: u64 = 2_000;

fn poll_default_ms() -> u64 {
    std::env::var("FAKE_CLAUDE_POLL_DEFAULT_MS").ok().and_then(|ms| ms.parse().ok()).unwrap_or(POLL_DEFAULT_MS)
}

/// Longer than the hub takes over an agent's read, which can wait 10 s after another, so a server that's stuck fails
/// the call that reached it, rather than the test waiting on the turn.
const PATIENCE: Duration = Duration::from_secs(15);

static SERVERS: Mutex<BTreeMap<String, Given>> = Mutex::new(BTreeMap::new());

struct Given {
    spelled: Value,
    connected: Result<Arc<Server>, String>,
}

impl Given {
    fn connect(name: &str, spelled: &Value) -> Self {
        Self { spelled: spelled.clone(), connected: Server::connect(name, spelled).map(Arc::new) }
    }
}

/// Held while the kept tasks are read and written again, since each is followed on a different thread.
static KEEPING: Mutex<()> = Mutex::new(());

struct Server {
    name: String,
    address: String,
    path: String,
    authorization: String,
    tools: Vec<Value>,
}

/// Keeps a copy of the file as `last-mcp-config`, since the adapter removes it once the agent exits.
pub(crate) fn connect(args: &[String], state: &Path) {
    let kept = state.join("last-mcp-config");
    let Some(config) = flag(args, "--mcp-config") else {
        let _ = std::fs::remove_file(kept);
        return;
    };
    std::fs::copy(&config, kept).unwrap();
    let config: Value = serde_json::from_slice(&std::fs::read(config).unwrap()).unwrap();
    let servers = config["mcpServers"].as_object().unwrap();
    let given = servers.iter().map(|(name, spelled)| (name.clone(), Given::connect(name, spelled)));
    *SERVERS.lock() = given.collect();
}

pub(crate) fn reconnect(name: &str) -> Result<Value, String> {
    let spelled = SERVERS.lock().get(name).map(|given| given.spelled.clone());
    let again = Given::connect(name, &spelled.ok_or(format!("Server not found: {name}"))?);
    let answer = again.connected.clone().map(|_| Value::Null);
    SERVERS.lock().insert(name.to_string(), again);
    answer
}

/// The servers earlier sets named, which are all a set replaces, as the real CLI's are.
static NAMED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Answers once it has tried each server it adds, as the real CLI does. One named again as it was keeps its
/// connection.
pub(crate) fn set(servers: &Value) -> Result<Value, String> {
    let servers = servers.as_object().ok_or("servers isn't an object")?;
    let (mut added, mut errors) = (Vec::new(), serde_json::Map::new());
    let mut given = SERVERS.lock();
    let mut named = NAMED.lock();
    for (name, spelled) in servers {
        let same = given.get(name).is_some_and(|had| had.spelled == *spelled);
        if !same {
            let connecting = Given::connect(name, spelled);
            if let Err(failed) = &connecting.connected {
                errors.insert(name.clone(), json!(failed));
            }
            given.insert(name.clone(), connecting);
        }
        if !same || !named.contains(name) {
            added.push(name.clone());
        }
    }
    let removed: Vec<String> = named.iter().filter(|name| !servers.contains_key(*name)).cloned().collect();
    for name in &removed {
        given.remove(name);
    }
    *named = servers.keys().cloned().collect();
    Ok(json!({ "added": added, "removed": removed, "errors": errors }))
}

/// `None` when only the worker's server was given, so only a test that gives another sees `init` list any.
pub(crate) fn listed() -> Option<(Vec<Value>, Vec<String>)> {
    let given = SERVERS.lock();
    given.keys().find(|name| *name != SERVER)?;
    let (mut servers, mut tools) = (Vec::new(), Vec::new());
    for (name, Given { connected, .. }) in &*given {
        let status = if connected.is_ok() { "connected" } else { "failed" };
        servers.push(json!({ "name": name, "status": status, "source": "dynamic" }));
        let listed = connected.iter().flat_map(|server| &server.tools).filter_map(|tool| tool["name"].as_str());
        tools.extend(listed.map(|tool| format!("mcp__{name}__{tool}")));
    }
    Some((servers, tools))
}

pub(crate) fn call(turn: &mut Turn, command: &str) {
    let (tool, arguments) = command.split_once(' ').unwrap_or((command, "{}"));
    let (server, tool) = tool.split_once('/').unwrap_or((SERVER, tool));
    let arguments: Value = serde_json::from_str(arguments).unwrap();
    let tool_use_id = turn.named_tool_use(&format!("mcp__{server}__{tool}"), arguments.clone());
    match ask(server, tool, &tool_use_id, arguments) {
        Ok(Answered::Result(text, is_error)) => turn.tool_result(&tool_use_id, &text, is_error),
        Ok(Answered::Blocks(blocks, is_error)) => turn.tool_result_blocks(&tool_use_id, blocks, is_error),
        Ok(Answered::Task(task)) => in_the_background(turn, tool, &tool_use_id, &task),
        Err(failed) => turn.tool_result(&tool_use_id, &failed, true),
    }
}

enum Answered {
    /// What the tool said, and whether it failed.
    Result(String, bool),
    /// What the tool said in more than one block, such as a summary before the text or an image after, as blocks of
    /// the CLI's, and whether it failed.
    Blocks(Value, bool),
    Task(Value),
}

fn server() -> Result<Arc<Server>, String> {
    connected(SERVER)
}

fn connected(name: &str) -> Result<Arc<Server>, String> {
    let servers = SERVERS.lock();
    let given = servers.get(name).ok_or("no such MCP server was given")?;
    given.connected.clone().map_err(|failed| format!("{name} failed: {failed}"))
}

fn ask(server: &str, tool: &str, tool_use_id: &str, arguments: Value) -> Result<Answered, String> {
    let server = connected(server)?;
    let Some(definition) = server.tools.iter().find(|listed| listed["name"] == tool) else {
        return Err(format!("{} has no tool {tool}", server.name));
    };
    let params = json!({ "name": tool, "arguments": arguments, "_meta": { "claudecode/toolUseId": tool_use_id } });
    let result = server.request("tools/call", Some(tool), params)?;
    if result["resultType"] == "task" {
        return Ok(Answered::Task(result));
    }
    let text = result["content"][0]["text"].as_str().ok_or(format!("{} said nothing", server.name))?;
    let is_error = result["isError"].as_bool().unwrap_or(false);
    let content = result["content"].as_array().map_or_default(Vec::as_slice);
    if server.name == SERVER {
        if content.len() != 1 || content[0]["type"] != "text" {
            return Err(format!("{tool} must return one text block"));
        }
        check_answer(tool, definition, &result, text, is_error)?;
    }
    if content.len() > 1 {
        let blocks = content.iter().map(|block| match block["type"].as_str() {
            Some("image") => json!({ "type": "image",
                "source": { "type": "base64", "data": block["data"], "media_type": block["mimeType"] } }),
            _ => json!({ "type": "text", "text": block["text"] }),
        });
        return Ok(Answered::Blocks(blocks.collect(), is_error));
    }
    Ok(Answered::Result(text.to_string(), is_error))
}

/// Check the answer against what this connection discovered, before simulating a text-only client.
fn check_answer(tool: &str, definition: &Value, result: &Value, text: &str, failed: bool) -> Result<(), String> {
    let body: Value = serde_json::from_str(text).map_err(|e| format!("{tool} returned invalid JSON: {e}"))?;
    if failed {
        if result.get("structuredContent").is_some() || !body["code"].is_string() || !body["message"].is_string() {
            return Err(format!("{tool} needs a code and message in text only"));
        }
        return Ok(());
    }
    let record = &result["structuredContent"];
    if body != *record {
        return Err(format!("{tool} returned different text and structured content"));
    }
    let validator =
        jsonschema::validator_for(&definition["outputSchema"]).map_err(|e| format!("{tool} schema: {e}"))?;
    validator.validate(record).map_err(|e| format!("{tool} at {}: {e}", e.instance_path()))
}

/// Kept beside the conversation until the task ends, as the real CLI keeps one, so `--resume` follows it again.
#[derive(Clone)]
struct Followed {
    /// The CLI's own ID for it.
    id: String,
    /// The server's ID for it.
    task_id: String,
    tool_use_id: String,
    description: String,
    /// A launch follows the task again only at the same URL and token, the only case seen of the real CLI.
    url: String,
    authorization: String,
}

fn in_the_background(turn: &mut Turn, tool: &str, tool_use_id: &str, task: &Value) {
    let server = server().unwrap();
    let followed = Followed {
        id: format!("task_{tool_use_id}"),
        task_id: task["taskId"].as_str().unwrap().to_string(),
        tool_use_id: tool_use_id.to_string(),
        description: format!("{SERVER}/{tool}"),
        url: server.url(),
        authorization: server.authorization.clone(),
    };
    background::started(turn.config, turn.out, &followed.id, "mcp_task", tool_use_id, &followed.description);
    background::watch_for_sigterm(turn.config, turn.out);
    turn.tool_result(tool_use_id, &format!("The task {} was moved to the background.", followed.task_id), false);
    change_kept(turn.config, |kept| kept.push(followed.clone()));
    follow(turn.config, turn.out, followed, poll_interval(task));
}

/// Lists the tasks a launch before this one left before any prompt, as the real CLI does.
pub(crate) fn follow_again(args: &[String], config: &Config, out: &Out) {
    let Ok(server) = server() else { return };
    if flag(args, "--resume").is_none() {
        return;
    }
    let kept = {
        let _keeping = KEEPING.lock();
        kept(config)
    };
    let at_the_same =
        |followed: &Followed| followed.url == server.url() && followed.authorization == server.authorization;
    for followed in kept.into_iter().filter(at_the_same) {
        background::started(config, out, &followed.id, "mcp_task", &followed.tool_use_id, &followed.description);
        background::watch_for_sigterm(config, out);
        follow(config, out, followed, Duration::from_millis(poll_default_ms()));
    }
}

/// Once the task ends, the agent picks up by itself, as the real CLI starts a turn with a `<task-notification>`.
#[expect(
    clippy::disallowed_methods,
    reason = "the interval the server last gave between asks after a task, as the real CLI keeps to"
)]
fn follow(config: &Config, out: &Out, followed: Followed, mut poll: Duration) {
    let (config, out) = (config.clone(), out.clone());
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(poll);
            let asked = json!({ "taskId": followed.task_id });
            let Ok(task) = server().and_then(|server| server.request("tasks/get", Some(&followed.task_id), asked))
            else {
                continue;
            };
            poll = poll_interval(&task);
            let (status, said) = match task["status"].as_str() {
                Some("completed") => ("completed", task["result"]["content"][0]["text"].as_str()),
                // The real CLI calls a cancelled task failed too.
                Some("cancelled" | "failed") => ("failed", task["statusMessage"].as_str()),
                _ => continue,
            };
            let told = format!("say:{}", said.unwrap_or_default().lines().next().unwrap_or_default().replace(';', ","));
            change_kept(&config, |kept| kept.retain(|other| other.id != followed.id));
            background::finished(&config, &out, &followed.id, status);
            return background::pick_up_again(&config, told);
        }
    });
}

fn kept_at(config: &Config) -> PathBuf {
    config.conversation.with_extension("mcp-tasks")
}

fn change_kept(config: &Config, change: impl FnOnce(&mut Vec<Followed>)) {
    let _keeping = KEEPING.lock();
    let mut kept = kept(config);
    change(&mut kept);
    keep(config, &kept);
}

fn kept(config: &Config) -> Vec<Followed> {
    let kept: Vec<Value> =
        std::fs::read(kept_at(config)).ok().and_then(|kept| serde_json::from_slice(&kept).ok()).unwrap_or_default();
    let field = |followed: &Value, name: &str| followed[name].as_str().unwrap_or_default().to_string();
    kept.iter()
        .map(|followed| Followed {
            id: field(followed, "id"),
            task_id: field(followed, "task_id"),
            tool_use_id: field(followed, "tool_use_id"),
            description: field(followed, "description"),
            url: field(followed, "url"),
            authorization: field(followed, "authorization"),
        })
        .collect()
}

fn keep(config: &Config, kept: &[Followed]) {
    let kept: Vec<_> = kept
        .iter()
        .map(|followed| {
            json!({ "id": followed.id, "task_id": followed.task_id, "tool_use_id": followed.tool_use_id,
                "description": followed.description, "url": followed.url, "authorization": followed.authorization })
        })
        .collect();
    std::fs::write(kept_at(config), serde_json::to_vec(&kept).unwrap()).unwrap();
}

fn poll_interval(task: &Value) -> Duration {
    let (least, most) = POLL_BOUNDS_MS;
    Duration::from_millis(task["pollIntervalMs"].as_u64().unwrap_or_else(poll_default_ms).clamp(least, most))
}

impl Server {
    fn connect(name: &str, spelled: &Value) -> Result<Self, String> {
        let url = spelled["url"].as_str().unwrap();
        let (address, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let mut server = Server {
            name: name.to_string(),
            address: address.to_string(),
            path: format!("/{path}"),
            authorization: spelled["headers"]["Authorization"].as_str().unwrap().to_string(),
            tools: Vec::new(),
        };
        server.request("server/discover", None, json!({}))?;
        let listed = server.request("tools/list", None, json!({}))?;
        let tools = listed["tools"].as_array().ok_or(format!("{name} listed no tools"))?;
        server.tools.clone_from(tools);
        Ok(server)
    }

    fn url(&self) -> String {
        format!("http://{}{}", self.address, self.path)
    }

    fn request(&self, method: &str, name: Option<&str>, mut params: Value) -> Result<Value, String> {
        let server = &self.name;
        let offers_tasks = method != "tools/call" || std::env::var(TAKES_TASKS).is_ok_and(|set| set == "1");
        let meta = params.as_object_mut().unwrap().entry("_meta").or_insert_with(|| json!({}));
        meta["io.modelcontextprotocol/protocolVersion"] = json!(VERSION);
        if offers_tasks {
            meta["io.modelcontextprotocol/clientCapabilities"] = json!({ "extensions": { TASKS: {} } });
        }
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
        let name = name.map_or_default(|name| format!("Mcp-Name: {name}\r\n"));
        let request = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nAuthorization: {}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nMCP-Protocol-Version: {VERSION}\r\nMcp-Method: {method}\r\n\
             {name}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.path,
            self.address,
            self.authorization,
            body.len(),
        );
        let address: SocketAddr = self.address.parse().map_err(|_| format!("{server} is at {}", self.address))?;
        let mut stream =
            TcpStream::connect_timeout(&address, PATIENCE).map_err(|e| format!("{server} can't be reached: {e}"))?;
        stream
            .set_read_timeout(Some(PATIENCE))
            .and(stream.set_write_timeout(Some(PATIENCE)))
            .map_err(|e| e.to_string())?;
        stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;
        let mut response = String::new();
        stream.read_to_string(&mut response).map_err(|e| e.to_string())?;
        let (head, body) = response.split_once("\r\n\r\n").ok_or(format!("{server} answered {response:?}"))?;
        let reply: Value = serde_json::from_str(body).map_err(|_| format!("{server} answered {head}"))?;
        if reply["result"].is_null() {
            return Err(format!("{server} refused {method}: {}", reply["error"]));
        }
        Ok(reply["result"].clone())
    }
}
