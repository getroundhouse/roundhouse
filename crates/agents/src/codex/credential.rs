//! One loopback listener for the life of one app-server. Its credential command runs on the worker, including on a
//! local launch. Only the helper gets an access token and only through the socket, never in argv or an environment.

use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use protocol::client::ErrorCode;
use protocol::event::{FailureKind, RequestFailure};
use protocol::model::{AgentLogin, LoginToken};
use protocol::worker::RenewAgentLogin;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::starting::{self, Launched};
use crate::{AgentError, AgentOptions, RenewLogin};

const HANDLE: &str = "ROUNDHOUSE_CODEX_CREDENTIAL";
pub(super) const PROVIDER: &str = "roundhouse_chatgpt";
// Leave the helper time to report a lost connection before Codex stops it at 30 seconds.
const WITHIN: Duration = Duration::from_secs(25);

/// Codex includes the command's stderr in its turn error. Never pass through the hub's message or a socket error.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(tag = "roundhouse_codex_login", rename_all = "snake_case")]
enum Failure {
    Account,
    Renewal,
    Unreachable,
}

/// The app-server puts the helper's stderr after the executable path and exit status.
pub(super) fn failure(message: &str) -> Option<RequestFailure> {
    let command = message.strip_prefix("provider auth command ")?;
    let (_, report) = command.rsplit_once(": ")?;
    let (kind, message) = match serde_json::from_str::<Failure>(report).ok()? {
        Failure::Account => (
            FailureKind::SignIn,
            "Check this chat’s ChatGPT account in Settings → Agents. If it’s disconnected, choose Connect again.",
        ),
        Failure::Renewal => (FailureKind::Unknown, "The hub couldn’t renew access to ChatGPT. Try again."),
        Failure::Unreachable => (FailureKind::Unknown, "Codex couldn’t get a login from the worker. Try again."),
    };
    Some(RequestFailure { kind, message: message.into(), resets_at_ms: None })
}

/// The worker binary's hidden command. Never let a partial answer be taken for a credential.
pub fn print_credential(env: impl FnOnce(&str) -> Option<String>) -> io::Result<ExitCode> {
    match receive(&env(HANDLE).unwrap_or_default()) {
        Ok(token) => {
            io::stdout().lock().write_all(token.as_str().as_bytes())?;
            Ok(ExitCode::SUCCESS)
        }
        Err(reason) => {
            serde_json::to_writer(io::stderr().lock(), &reason)?;
            Ok(ExitCode::FAILURE)
        }
    }
}

fn receive(handle: &str) -> Result<LoginToken, Failure> {
    let reply = request(handle).map_err(|_| Failure::Unreachable)?;
    let token = serde_json::from_slice::<Result<LoginToken, Failure>>(&reply).map_err(|_| Failure::Unreachable)??;
    if token.as_str().is_empty() || !token.as_str().as_bytes().iter().all(u8::is_ascii_graphic) {
        return Err(Failure::Unreachable);
    }
    Ok(token)
}

fn request(handle: &str) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::other("no credential for this Codex launch");
    let (port, key) = handle.split_once(':').ok_or_else(invalid)?;
    let port = port.parse::<u16>().map_err(|_| invalid())?;
    let key = uuid::Uuid::try_parse(key).map_err(|_| invalid())?;
    let mut stream = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), WITHIN)?;
    stream.set_read_timeout(Some(WITHIN))?;
    stream.set_write_timeout(Some(WITHIN))?;
    stream.write_all(key.as_bytes())?;
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    // The largest entire token response the hub accepts.
    if !(1..=256 * 1024).contains(&length) {
        return Err(invalid());
    }
    let mut reply = vec![0; length];
    stream.read_exact(&mut reply)?;
    Ok(reply)
}

pub(super) struct Credential(JoinHandle<()>);

impl Drop for Credential {
    fn drop(&mut self) {
        self.0.abort();
    }
}

enum Cache {
    Launched(Instant),
    Supplied(Instant),
    Refused,
}

impl Cache {
    async fn lookup(
        &mut self,
        login: &AgentLogin,
        worker: Option<&mpsc::Sender<RenewLogin>>,
    ) -> Result<AgentLogin, Failure> {
        // Codex doesn't say why it called. Before its cache expires, only a refusal makes it ask again.
        let can_reuse = match self {
            Self::Launched(at) if worker.is_none() || at.elapsed() < RenewAgentLogin::LAUNCH_WINDOW => {
                return Ok(login.clone());
            }
            Self::Launched(_) => true,
            Self::Supplied(at) => at.elapsed() >= RenewAgentLogin::CACHE_FOR,
            Self::Refused => false,
        };
        // A one-off has no run to renew.
        let worker = worker.ok_or(Failure::Account)?;
        // Keep a refusal across failed attempts, even after the interval passes.
        if !can_reuse {
            *self = Self::Refused;
        }
        let (reply, response) = oneshot::channel();
        let ask = RenewLogin { previous: login.token.clone(), can_reuse, reply };
        worker.send(ask).await.map_err(|_| Failure::Unreachable)?;
        response.await.map_err(|_| Failure::Unreachable)?.map_err(|error| {
            if matches!(error.code, ErrorCode::Conflict | ErrorCode::NotFound | ErrorCode::Unauthorized) {
                Failure::Account
            } else {
                Failure::Renewal
            }
        })
    }
}

async fn serve(
    listener: TcpListener,
    key: uuid::Uuid,
    mut login: AgentLogin,
    worker: Option<mpsc::Sender<RenewLogin>>,
    mut cache: Cache,
) {
    while let Ok((mut connection, _)) = listener.accept().await {
        let mut request = [0; 16];
        let read = tokio::time::timeout(Duration::from_secs(2), connection.read_exact(&mut request)).await;
        if !matches!(read, Ok(Ok(_))) || &request != key.as_bytes() {
            continue;
        }
        let answer = cache.lookup(&login, worker.as_ref()).await;
        let reply = answer.as_ref().map(|access| &access.token);
        let Ok(bytes) = serde_json::to_vec(&reply) else { return };
        let Ok(length) = u32::try_from(bytes.len()) else { return };
        let write = async {
            connection.write_u32(length).await?;
            connection.write_all(&bytes).await
        };
        // Codex starts its timer after the helper exits. Start ours just before sending the answer.
        let now = Instant::now();
        let sent = matches!(tokio::time::timeout(WITHIN, write).await, Ok(Ok(())));
        if let Ok(access) = answer {
            if sent {
                login = access;
                cache = Cache::Supplied(now);
            }
        } else if worker.is_none() {
            return;
        }
    }
}

pub(super) async fn start(
    bin: &Path,
    cwd: &Path,
    env: &[(String, String)],
    options: &AgentOptions,
    allow_apps: bool,
) -> Result<(Launched, Option<Credential>), AgentError> {
    let args = super::launch::arguments(options, allow_apps);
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
    let interval = if options.renewal.is_some() { RenewAgentLogin::CACHE_FOR.as_millis() } else { 0 };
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
    let serving = tokio::spawn(serve(listener, key, login.clone(), options.renewal.clone(), cache));
    Ok((launched, Some(Credential(serving))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(value: &str) -> AgentLogin {
        AgentLogin { token: LoginToken::new(value) }
    }

    async fn command(handle: &str) -> Result<LoginToken, Failure> {
        let handle = handle.to_owned();
        tokio::task::spawn_blocking(move || receive(&handle)).await.unwrap()
    }

    async fn pass(minutes: u64) {
        tokio::time::pause();
        tokio::time::advance(Duration::from_mins(minutes)).await;
        tokio::time::resume();
    }

    #[tokio::test]
    async fn a_delayed_first_lookup_and_an_expired_cache_can_reuse_the_token() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let key = uuid::Uuid::new_v4();
        let handle = format!("{}:{key}", listener.local_addr().unwrap().port());
        let (renew, mut requests) = mpsc::channel(1);
        let cache = Cache::Launched(Instant::now());
        let _serving = Credential(tokio::spawn(serve(listener, key, token("launch"), Some(renew), cache)));

        for (minutes, previous, can_reuse, returned) in [
            (2, "launch", true, Some("fresh")),
            (5, "fresh", true, Some("fresh")),
            (0, "fresh", false, Some("replacement")),
            (60, "replacement", true, None),
            (0, "replacement", true, Some("later")),
        ] {
            pass(minutes).await;
            let (answer, ()) = tokio::join!(command(&handle), async {
                let next = tokio::time::timeout(Duration::from_secs(5), requests.recv()).await.unwrap().unwrap();
                assert_eq!(next.can_reuse, can_reuse);
                assert_eq!(next.previous.as_str(), previous);
                if let Some(value) = returned {
                    next.reply.send(Ok(token(value))).unwrap();
                }
            });
            assert_eq!(answer, returned.map(LoginToken::new).ok_or(Failure::Unreachable));
        }
    }

    #[tokio::test]
    async fn only_this_launch_can_ask_and_a_failed_renewal_never_returns_the_refused_token() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let key = uuid::Uuid::new_v4();
        let handle = format!("{port}:{key}");
        let (renew, mut requests) = mpsc::channel(1);
        let cache = Cache::Launched(Instant::now());
        let serving = Credential(tokio::spawn(serve(listener, key, token("before"), Some(renew), cache)));
        assert_eq!(command(&format!("{port}:{}", uuid::Uuid::new_v4())).await, Err(Failure::Unreachable));
        assert_eq!(command(&handle).await.unwrap().as_str(), "before");
        assert!(requests.try_recv().is_err());

        for (code, reason) in [(ErrorCode::Conflict, Failure::Account), (ErrorCode::Unavailable, Failure::Renewal)] {
            let (answer, ()) = tokio::join!(command(&handle), async {
                let next = requests.recv().await.unwrap();
                assert!(!next.can_reuse);
                assert_eq!(next.previous.as_str(), "before");
                next.reply.send(Err(protocol::client::ApiError::new(code, "private detail"))).unwrap();
            });
            assert_eq!(answer, Err(reason));
            pass(5).await;
        }

        let (answer, ()) = tokio::join!(command(&handle), async {
            let next = requests.recv().await.unwrap();
            assert!(!next.can_reuse);
            assert_eq!(next.previous.as_str(), "before");
            next.reply.send(Ok(token("after"))).unwrap();
        });
        assert_eq!(answer.unwrap().as_str(), "after");

        let (answer, ()) = tokio::join!(command(&handle), async {
            let next = requests.recv().await.unwrap();
            assert!(!next.can_reuse);
            assert_eq!(next.previous.as_str(), "after");
            drop(next.reply);
        });
        assert_eq!(answer, Err(Failure::Unreachable));
        drop(serving);
        assert!(requests.recv().await.is_none());
    }

    #[test]
    fn unrelated_provider_errors_are_left_to_codex() {
        let other = "provider auth command `other` exited with status exit status: 1: permission denied";
        assert!(failure(other).is_none());
        let unrelated = r#"another command failed: {"roundhouse_codex_login":"account"}"#;
        assert!(failure(unrelated).is_none());
    }

    #[tokio::test]
    async fn a_one_off_fails_when_refused_instead_of_offering_the_same_token_again() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let key = uuid::Uuid::new_v4();
        let handle = format!("{}:{key}", listener.local_addr().unwrap().port());
        let serving = tokio::spawn(serve(listener, key, token("one-off"), None, Cache::Launched(Instant::now())));
        assert_eq!(command(&handle).await.unwrap().as_str(), "one-off");
        assert_eq!(command(&handle).await, Err(Failure::Account));
        serving.await.unwrap();
    }

    #[tokio::test]
    async fn a_truncated_reply_never_gives_codex_part_of_a_token() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let key = uuid::Uuid::new_v4();
        let handle = format!("{}:{key}", listener.local_addr().unwrap().port());
        let (answer, ()) = tokio::join!(command(&handle), async {
            let (mut connection, _) = listener.accept().await.unwrap();
            let mut request = [0; 16];
            connection.read_exact(&mut request).await.unwrap();
            assert_eq!(&request, key.as_bytes());
            let partial = br#"{"Ok":"partial"}"#;
            connection.write_u32(u32::try_from(partial.len() + 1).unwrap()).await.unwrap();
            connection.write_all(partial).await.unwrap();
        });
        assert_eq!(answer, Err(Failure::Unreachable));
    }
}
