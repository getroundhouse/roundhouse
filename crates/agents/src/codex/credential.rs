//! One loopback listener for the life of one app-server. Its credential command runs on the worker, including on a
//! local launch. Only the helper gets an access token and only through the socket, never in argv or an environment.

use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpStream};
use std::path::Path;
use std::time::Duration;

use protocol::model::AgentLogin;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::starting::{self, Launched};
use crate::{AgentError, AgentOptions, RenewLogin};

const HANDLE: &str = "ROUNDHOUSE_CODEX_CREDENTIAL";
pub(super) const PROVIDER: &str = "roundhouse_chatgpt";
const WITHIN: Duration = Duration::from_secs(25);

/// The worker binary's hidden command. Never let a partial answer be taken for a credential.
pub fn print_credential() -> io::Result<()> {
    let handle = std::env::var(HANDLE).map_err(|_| io::Error::other("missing credential handle"))?;
    let token = receive(&handle)?;
    std::io::stdout().lock().write_all(&token)
}

fn receive(handle: &str) -> io::Result<Vec<u8>> {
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
    let mut token = vec![0; length];
    stream.read_exact(&mut token)?;
    if !token.iter().all(u8::is_ascii_graphic) {
        return Err(invalid());
    }
    Ok(token)
}

pub(super) struct Credential(JoinHandle<()>);

impl Drop for Credential {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn serve(listener: TcpListener, key: uuid::Uuid, mut login: AgentLogin, renew: Option<mpsc::Sender<RenewLogin>>) {
    let mut given = false;
    while let Ok((mut connection, _)) = listener.accept().await {
        let mut request = [0; 16];
        let read = tokio::time::timeout(Duration::from_secs(2), connection.read_exact(&mut request)).await;
        if !matches!(read, Ok(Ok(_))) || &request != key.as_bytes() {
            continue;
        }
        // With refresh_interval_ms = 0, Codex calls again only after a refusal. A one-off has no run to renew.
        if given {
            let Some(renew) = &renew else { return };
            let (reply, response) = oneshot::channel();
            if renew.send(RenewLogin { refused: login.token.clone(), reply }).await.is_err() {
                return;
            }
            let Ok(Ok(new)) = response.await else { continue };
            login = new;
        }
        let token = login.token.as_str().as_bytes();
        let Ok(length) = u32::try_from(token.len()) else { return };
        let write = async {
            connection.write_u32(length).await?;
            connection.write_all(token).await
        };
        given = matches!(tokio::time::timeout(WITHIN, write).await, Ok(Ok(())));
    }
}

pub(super) async fn start(
    bin: &Path,
    cwd: &Path,
    env: &[(String, String)],
    options: &AgentOptions,
) -> Result<(Launched, Option<Credential>), AgentError> {
    let Some(login) = &options.login else {
        return starting::start_piped("Codex", bin, &super::launch::ARGS, cwd, env, options)
            .map(|launched| (launched, None));
    };
    let fail = |e: io::Error| AgentError::Refused(format!("couldn't start the Codex credential command: {e}"));
    let helper = std::env::current_exe().map_err(fail)?;
    let helper =
        helper.to_str().ok_or_else(|| AgentError::Refused("the credential command path isn't UTF-8".into()))?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.map_err(fail)?;
    let key = uuid::Uuid::new_v4();
    let handle = format!("{}:{key}", listener.local_addr().map_err(fail)?.port());
    let mut command = starting::piped(bin, cwd);
    command.args(super::launch::ARGS).envs(env.iter().map(|(name, value)| (name, value)));
    command.env(HANDLE, handle);
    // Replace the provider in full. Clear just our handle in the shell, keeping the person's own exclusion list.
    let provider = format!(
        r#"model_providers.{PROVIDER}={{name="ChatGPT plan",base_url="https://api.openai.com/v1",wire_api="responses",supports_websockets=false,auth={{command={},args=["codex-credential"],timeout_ms=30000,refresh_interval_ms=0}}}}"#,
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
    let child = starting::start(&mut command, bin, cwd, &options.environment)?;
    let launched = Launched::new("Codex", bin, child, options.pid_file.as_deref())?;
    let serving = tokio::spawn(serve(listener, key, login.clone(), options.renewal.clone()));
    Ok((launched, Some(Credential(serving))))
}

#[cfg(test)]
mod tests {
    use protocol::model::LoginToken;

    use super::*;

    fn token(value: &str) -> AgentLogin {
        AgentLogin { token: LoginToken::new(value) }
    }

    async fn command(handle: &str) -> io::Result<Vec<u8>> {
        let handle = handle.to_owned();
        tokio::task::spawn_blocking(move || receive(&handle)).await.unwrap()
    }

    #[tokio::test]
    async fn only_this_launch_can_ask_and_only_a_second_call_asks_the_worker_to_renew() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let key = uuid::Uuid::new_v4();
        let handle = format!("{port}:{key}");
        let (renew, mut requests) = mpsc::channel(1);
        let serving = Credential(tokio::spawn(serve(listener, key, token("before"), Some(renew))));
        assert!(command(&format!("{port}:{}", uuid::Uuid::new_v4())).await.is_err());
        assert_eq!(command(&handle).await.unwrap(), b"before");
        assert!(requests.try_recv().is_err());
        let (answer, ()) = tokio::join!(command(&handle), async {
            let next = requests.recv().await.unwrap();
            assert_eq!(next.refused.as_str(), "before");
            next.reply.send(Ok(token("after"))).unwrap();
        });
        assert_eq!(answer.unwrap(), b"after");
        drop(serving);
        assert!(requests.recv().await.is_none());
    }

    #[tokio::test]
    async fn a_one_off_fails_when_refused_instead_of_offering_the_same_token_again() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let key = uuid::Uuid::new_v4();
        let handle = format!("{}:{key}", listener.local_addr().unwrap().port());
        let serving = tokio::spawn(serve(listener, key, token("one-off"), None));
        assert_eq!(command(&handle).await.unwrap(), b"one-off");
        assert!(command(&handle).await.is_err());
        serving.await.unwrap();
    }
}
