use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;
use tokio::time::{Instant, timeout_at};

use crate::AgentError;

/// Includes CLI initialization and loading project instructions; model turns have no RPC deadline.
pub const REPLY_WAIT: Duration = Duration::from_secs(30);

pub(crate) type RpcReply = Result<Value, AgentError>;

/// ACP requires `"jsonrpc": "2.0"`, and Codex's app-server omits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    Bare,
    JsonRpc2,
}

impl Dialect {
    pub(crate) fn framed(self, mut message: Value) -> Value {
        if self == Dialect::JsonRpc2 {
            message["jsonrpc"] = json!("2.0");
        }
        message
    }
}

/// Whether nothing came of the request. Not one that may not have reached the CLI, one whose answer didn't come, or one
/// the CLI took and failed on.
pub(crate) fn refused(error: &AgentError) -> bool {
    matches!(error, AgentError::Refused(_) | AgentError::UnknownRequest(_))
}

type Stdin = Box<dyn AsyncWrite + Unpin + Send>;

pub(crate) struct Rpc {
    stdin: tokio::sync::Mutex<Option<Stdin>>,
    dialect: Dialect,
    peer: &'static str,
    next: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<RpcReply>>>,
    tap: Option<crate::tap::Tap>,
}

impl Rpc {
    pub(crate) fn new(
        stdin: impl AsyncWrite + Unpin + Send + 'static,
        dialect: Dialect,
        peer: &'static str,
        tap: Option<crate::tap::Tap>,
    ) -> Self {
        Self {
            stdin: tokio::sync::Mutex::new(Some(Box::new(stdin))),
            dialect,
            peer,
            next: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            tap,
        }
    }

    pub(crate) fn next_id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    /// Registers no waiter, for a caller that reads the reply on the ordered event stream.
    pub(crate) async fn write_request(&self, id: u64, method: &str, params: Value) -> Result<(), AgentError> {
        self.write(&self.dialect.framed(json!({ "id": id, "method": method, "params": params }))).await
    }

    /// Doesn't wait for the reply, for a call that spans a turn.
    pub(crate) async fn send_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(u64, oneshot::Receiver<RpcReply>), AgentError> {
        let id = self.next_id();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        if let Err(error) = self.write_request(id, method, params).await {
            self.pending.lock().remove(&id);
            return Err(error);
        }
        Ok((id, rx))
    }

    pub(crate) async fn ask(&self, method: &str, params: Value) -> RpcReply {
        let (id, rx) = self.send_request(method, params).await?;
        match tokio::time::timeout(REPLY_WAIT, rx).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(AgentError::Exited),
            Err(_) => {
                self.pending.lock().remove(&id);
                Err(AgentError::NoAnswer)
            }
        }
    }

    /// Like [`Rpc::ask`], but `by` limits sending the request too, as [`Rpc::write_by`] does.
    pub(crate) async fn ask_by(&self, by: Instant, method: &str, params: Value) -> RpcReply {
        let id = self.next_id();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().insert(id, tx);
        let request = self.dialect.framed(json!({ "id": id, "method": method, "params": params }));
        let answer = match self.write_by(by, &request).await {
            Ok(()) => timeout_at(by, rx)
                .await
                .map_or(Err(AgentError::NoAnswer), |answer| answer.unwrap_or(Err(AgentError::Exited))),
            Err(error) => Err(error),
        };
        self.pending.lock().remove(&id);
        answer
    }

    pub(crate) async fn notify(&self, method: &str, params: Value) -> Result<(), AgentError> {
        self.write(&self.dialect.framed(json!({ "method": method, "params": params }))).await
    }

    pub(crate) async fn reply(&self, id: Value, result: Value) -> Result<(), AgentError> {
        self.write(&self.dialect.framed(json!({ "id": id, "result": result }))).await
    }

    /// Refuses request `id` as one this side has no method for, JSON-RPC's -32601.
    pub(crate) async fn refuse(&self, id: Value, why: &str) -> Result<(), AgentError> {
        self.write(&self.dialect.framed(json!({ "id": id, "error": { "code": -32601, "message": why } }))).await
    }

    pub(crate) async fn write(&self, value: &Value) -> Result<(), AgentError> {
        let mut stdin = self.stdin.lock().await;
        self.send(stdin.as_mut().ok_or(AgentError::Exited)?, value).await
    }

    /// Like [`Rpc::write`], but gives up at `by`, including on a message ahead of it. Giving up partway through closes
    /// the CLI's input, since it would take whatever came next as the rest of this message.
    pub(crate) async fn write_by(&self, by: Instant, value: &Value) -> Result<(), AgentError> {
        let written = timeout_at(by, async {
            let mut open = self.stdin.lock().await;
            // Put back only once it's all written, so dropping this at any point before then closes it.
            let mut stdin = open.take().ok_or(AgentError::Exited)?;
            self.send(&mut stdin, value).await?;
            *open = Some(stdin);
            Ok(())
        });
        written.await.unwrap_or(Err(AgentError::NoAnswer))
    }

    async fn send(&self, stdin: &mut Stdin, value: &Value) -> Result<(), AgentError> {
        let mut bytes = serde_json::to_vec(value)?;
        bytes.push(b'\n');
        if let Some(tap) = &self.tap {
            tap.wrote(value);
        }
        stdin.write_all(&bytes).await?;
        stdin.flush().await?;
        Ok(())
    }

    pub(crate) fn decode_reply(&self, value: &Value) -> Option<(u64, RpcReply)> {
        if value.get("method").is_some() {
            return None;
        }
        let id = request_id(value)?;
        let reply = if let Some(error) = value.get("error") {
            let fallback = format!("{} refused the request", self.peer);
            let message = error["message"].as_str().unwrap_or(&fallback).to_owned();
            Err(match error["code"].as_i64() {
                Some(-32601) => AgentError::UnknownRequest(message),
                Some(-32603) => AgentError::Failed(message),
                _ => AgentError::Refused(message),
            })
        } else {
            value
                .get("result")
                .cloned()
                .ok_or_else(|| AgentError::Failed(format!("{} returned no RPC result", self.peer)))
        };
        Some((id, reply))
    }

    /// `true` when `value` is a response, which goes to its waiting caller, rather than a notification or a request.
    pub(crate) fn answered(&self, value: &Value) -> bool {
        if value.get("method").is_some() {
            return false;
        }
        let Some((id, reply)) = self.decode_reply(value) else {
            return value.get("result").is_some() || value.get("error").is_some();
        };
        if let Some(tx) = self.pending.lock().remove(&id) {
            let _ = tx.send(reply);
        }
        true
    }

    pub(crate) async fn close(&self) {
        *self.stdin.lock().await = None;
        self.pending.lock().clear();
    }
}

fn request_id(value: &Value) -> Option<u64> {
    let id = value.get("id")?;
    id.as_u64().or_else(|| id.as_str()?.parse::<u64>().ok())
}
