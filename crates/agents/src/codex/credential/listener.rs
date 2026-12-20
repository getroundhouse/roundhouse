use std::io;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Duration;

use protocol::capability::account::CredentialRequests;
use protocol::event::diagnostic::{Completion, LoginError, Route, Stage};
use protocol::model::AgentLogin;
use protocol::worker::{RenewAgentLogin, RenewedLogin};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::command::{Failure, HANDLE, PROVIDER, WITHIN};
use super::reporting;
use crate::credentials::CredentialReports;
use crate::starting::{self, Launched};
use crate::{AgentError, AgentOptions, AgentOutput, RenewLogin};

pub(in crate::codex) struct Credential {
    task: JoinHandle<()>,
    pub(in crate::codex) requests: Option<CredentialRequests>,
}

impl Credential {
    pub(super) fn new(task: JoinHandle<()>, requests: Option<CredentialRequests>) -> Self {
        Self { task, requests }
    }
}

impl Drop for Credential {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub(super) enum Cache {
    Launched(Instant),
    Supplied(Instant),
    Refused,
}

impl Cache {
    fn reuse(&self, one_off: bool) -> Option<bool> {
        // Codex doesn't say why it called. Before its cache expires, only a refusal makes it ask again.
        Some(match self {
            Self::Launched(at) if one_off || at.elapsed() < RenewAgentLogin::LAUNCH_WINDOW => {
                return None;
            }
            Self::Launched(_) => true,
            Self::Supplied(at) => at.elapsed() >= RenewAgentLogin::CACHE_FOR,
            Self::Refused => false,
        })
    }

    async fn lookup(
        &mut self,
        login: &AgentLogin,
        worker: Option<&mpsc::Sender<RenewLogin>>,
        attempt: u32,
        reuse: Option<bool>,
    ) -> Result<RenewedLogin, LoginError> {
        let Some(can_reuse) = reuse else { return Ok(RenewedLogin { token: login.token.clone(), supply: Some(1) }) };
        // A one-off has no run to renew.
        let worker = worker.ok_or(LoginError::Account)?;
        // Keep a refusal across failed attempts, even after the interval passes.
        if !can_reuse {
            *self = Self::Refused;
        }
        let (reply, response) = oneshot::channel();
        let ask = RenewLogin { attempt, previous: login.token.clone(), can_reuse, reply };
        worker.send(ask).await.map_err(|_| LoginError::Unreachable)?;
        response.await.map_err(|_| LoginError::Unreachable)?
    }
}

pub(super) async fn serve(
    listener: TcpListener,
    key: uuid::Uuid,
    mut login: AgentLogin,
    worker: Option<mpsc::Sender<RenewLogin>>,
    mut cache: Cache,
    output: Option<mpsc::Sender<AgentOutput>>,
) {
    let reporting = output.is_some();
    let mut reports = CredentialReports::new(output);
    while let Ok((mut connection, _)) = listener.accept().await {
        let mut request = [0; 16];
        let read = tokio::time::timeout(Duration::from_secs(2), connection.read_exact(&mut request)).await;
        if !matches!(read, Ok(Ok(_))) || &request != key.as_bytes() {
            continue;
        }
        let can_reuse = cache.reuse(worker.is_none());
        let route = if can_reuse.is_some() { Route::Hub } else { Route::LaunchCache };
        let attempt = reports.requested(route, can_reuse);
        let answer = cache.lookup(&login, worker.as_ref(), attempt.number, can_reuse).await;
        let reply = answer.as_ref().map(|access| &access.token).map_err(|error| match error {
            LoginError::Account => Failure::Account,
            LoginError::Renewal => Failure::Renewal,
            LoginError::Timeout | LoginError::Unreachable | LoginError::InvalidResponse | LoginError::Unknown => {
                Failure::Unreachable
            }
        });
        let Ok(bytes) = serde_json::to_vec(&reply) else { break };
        let Ok(length) = u32::try_from(bytes.len()) else { break };
        let write = async {
            connection.write_u32(length).await?;
            connection.write_all(&bytes).await
        };
        // Codex starts its timer after the helper exits. Start ours just before sending the answer.
        let now = Instant::now();
        let written = tokio::time::timeout(WITHIN, write).await;
        if reporting {
            match (&answer, &written) {
                (Err(LoginError::Timeout), _) => attempt.completed(None, Stage::Request, Completion::TimedOut),
                (Err(_), _) => attempt.completed(None, Stage::Request, Completion::Failed),
                (Ok(access), Err(_)) => attempt.completed(access.supply, Stage::Reply, Completion::TimedOut),
                (Ok(access), Ok(Err(_))) => attempt.completed(access.supply, Stage::Reply, Completion::Failed),
                (Ok(access), Ok(Ok(()))) => {
                    tokio::spawn(reporting::completion(connection, attempt, access.supply));
                }
            }
        }
        if let Ok(access) = answer {
            if matches!(written, Ok(Ok(()))) {
                login.token = access.token;
                cache = Cache::Supplied(now);
            }
        } else if worker.is_none() {
            return;
        }
    }
    reports.gap();
}

pub(in crate::codex) async fn start(
    bin: &Path,
    cwd: &Path,
    env: &[(String, String)],
    options: &AgentOptions,
    allow_apps: bool,
    output: &mpsc::Sender<AgentOutput>,
) -> Result<(Launched, Option<Credential>), AgentError> {
    let args = crate::codex::launch::arguments(options, allow_apps);
    let Some(login) = &options.login else {
        return starting::start_piped("Codex", bin, &args, cwd, env, options).map(|launched| (launched, None));
    };
    let fail = |e: io::Error| AgentError::Refused(format!("couldn't start the Codex credential command: {e}"));
    let helper = std::env::current_exe().map_err(fail)?;
    let helper =
        helper.to_str().ok_or_else(|| AgentError::Refused("the credential command path isn't UTF-8".into()))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.map_err(fail)?;
    let key = uuid::Uuid::new_v4();
    let handle = format!("{}:{key}", listener.local_addr().map_err(fail)?.port());
    let mut command = starting::piped(bin, cwd);
    command.args(args).envs(env.iter().map(|(name, value)| (name, value)));
    command.env(HANDLE, handle);
    let requests = options.renewal.as_ref().map(|_| super::super::claims::credential_requests());
    let interval = requests.and_then(|claim| claim.refresh_interval_ms).unwrap_or(0);
    // Replace the provider in full. Clear just our handle in the shell, keeping the person's own exclusion list.
    let provider = format!(
        r#"model_providers.{PROVIDER}={{name="ChatGPT plan",base_url="https://api.openai.com/v1",wire_api="responses",supports_websockets=false,auth={{command={},args=["codex-credential"],timeout_ms=30000,refresh_interval_ms={interval}}}}}"#,
        serde_json::Value::from(helper)
    );
    command.args([
        "-c",
        &format!(r#"model_provider="{PROVIDER}""#),
        "-c",
        &provider,
        "-c",
        &format!(r#"shell_environment_policy.set.{HANDLE}="""#),
    ]);
    let cache = Cache::Launched(Instant::now());
    let child = starting::start(&mut command, bin, cwd, &options.environment)?;
    let launched = Launched::new("Codex", bin, child, options.pid_file.as_deref())?;
    let serving = tokio::spawn(serve(
        listener,
        key,
        login.clone(),
        options.renewal.clone(),
        cache,
        requests.map(|_| output.clone()),
    ));
    Ok((launched, Some(Credential::new(serving, requests))))
}
