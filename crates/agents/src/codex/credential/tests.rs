use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use protocol::event::diagnostic::{Completion, LoginError, Report, Route, Stage};
use protocol::model::{AgentLogin, LoginToken};
use protocol::worker::RenewedLogin;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::command::{Failure, failure, receive, write_credential};
use super::listener::{Cache, Credential, serve};
use crate::AgentOutput;

fn token(value: &str) -> AgentLogin {
    AgentLogin { token: LoginToken::new(value) }
}

fn renewed(value: &str) -> RenewedLogin {
    RenewedLogin { token: LoginToken::new(value), supply: Some(703) }
}

async fn command(handle: &str) -> Result<LoginToken, Failure> {
    let handle = handle.to_owned();
    tokio::task::spawn_blocking(move || {
        receive(&handle).map(|(token, socket)| {
            let mut stdout = Vec::new();
            write_credential(&token, socket, &mut stdout).unwrap();
            assert_eq!(stdout, token.as_str().as_bytes());
            token
        })
    })
    .await
    .unwrap()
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
    let _serving = Credential::new(tokio::spawn(serve(listener, key, token("launch"), Some(renew), cache, None)), None);

    for (minutes, previous, can_reuse, returned) in [
        (2, "launch", true, Some("fresh")),
        (5, "fresh", true, Some("fresh")),
        (0, "fresh", false, Some("replacement")),
        (60, "replacement", true, None),
        (0, "replacement", true, Some("later")),
    ] {
        pass(minutes).await;
        let (answer, ()) = tokio::join!(command(&handle), async {
            let next = waiting::task::for_signal("credential renewal request", requests.recv()).await.unwrap();
            assert_eq!(next.can_reuse, can_reuse);
            assert_eq!(next.previous.as_str(), previous);
            if let Some(value) = returned {
                next.reply.send(Ok(renewed(value))).unwrap();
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
    let serving = Credential::new(tokio::spawn(serve(listener, key, token("before"), Some(renew), cache, None)), None);
    assert_eq!(command(&format!("{port}:{}", uuid::Uuid::new_v4())).await, Err(Failure::Unreachable));
    assert_eq!(command(&handle).await.unwrap().as_str(), "before");
    assert!(requests.try_recv().is_err());

    for (code, reason) in [(LoginError::Account, Failure::Account), (LoginError::Renewal, Failure::Renewal)] {
        let (answer, ()) = tokio::join!(command(&handle), async {
            let next = requests.recv().await.unwrap();
            assert!(!next.can_reuse);
            assert_eq!(next.previous.as_str(), "before");
            next.reply.send(Err(code)).unwrap();
        });
        assert_eq!(answer, Err(reason));
        pass(5).await;
    }

    let (answer, ()) = tokio::join!(command(&handle), async {
        let next = requests.recv().await.unwrap();
        assert!(!next.can_reuse);
        assert_eq!(next.previous.as_str(), "before");
        next.reply.send(Ok(renewed("after"))).unwrap();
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
    let serving = tokio::spawn(serve(listener, key, token("one-off"), None, Cache::Launched(Instant::now()), None));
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

#[tokio::test]
async fn the_worker_reports_delivery_when_the_command_writes_the_replacement() {
    check_delivery(Vec::new(), Completion::Sent).await;
}

#[tokio::test]
async fn the_worker_reports_failure_when_writing_or_flushing_the_replacement_fails() {
    check_delivery(&mut [][..], Completion::Failed).await;
    check_delivery(io::BufWriter::new(&mut [][..]), Completion::Failed).await;
}

async fn check_delivery(stdout: impl io::Write + Send + 'static, expected: Completion) {
    use protocol::event::EventBody;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let key = uuid::Uuid::new_v4();
    let handle = format!("{}:{key}", listener.local_addr().unwrap().port());
    let (renew, mut requests) = mpsc::channel(1);
    let (output, mut events) = mpsc::channel(4);
    let _serving = Credential::new(
        tokio::spawn(serve(listener, key, token("old"), Some(renew), Cache::Refused, Some(output))),
        Some(crate::codex::claims::credential_requests()),
    );
    let helper = tokio::task::spawn_blocking(move || {
        let (replacement, socket) = receive(&handle).unwrap();
        assert_eq!(replacement.as_str(), "new");
        write_credential(&replacement, socket, stdout)
    });
    let ask = requests.recv().await.unwrap();
    assert_eq!(ask.attempt, 1);
    ask.reply.send(Ok(renewed("new"))).unwrap();
    let wrote = helper.await.unwrap();
    assert_eq!(wrote.is_ok(), expected == Completion::Sent);
    let mut facts = Vec::new();
    for _ in 0..2 {
        let event = waiting::task::for_signal("credential delivery diagnostic", events.recv()).await.unwrap();
        let AgentOutput::Event { body: EventBody::Diagnostic { fact }, timing: Some(_), raw: None, .. } = event else {
            panic!()
        };
        facts.push(*fact);
    }
    assert!(
        matches!(
            facts.as_slice(),
            [
                Report::CredentialRequested { attempt: 1, route: Route::Hub, .. },
                Report::HelperCompleted {
                    attempt: 1,
                    supply: Some(703),
                    stage: Stage::Write,
                    result,
                    ..
                }
            ] if *result == expected
        ),
        "{facts:?}"
    );
}

#[tokio::test]
async fn a_renewal_deadline_is_distinct_from_a_hub_error() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let key = uuid::Uuid::new_v4();
    let handle = format!("{}:{key}", listener.local_addr().unwrap().port());
    let (renew, mut requests) = mpsc::channel(1);
    let (output, mut events) = mpsc::channel(4);
    let _serving = Credential::new(
        tokio::spawn(serve(listener, key, token("old"), Some(renew), Cache::Refused, Some(output))),
        Some(crate::codex::claims::credential_requests()),
    );
    for (error, expected) in [(LoginError::Timeout, Completion::TimedOut), (LoginError::Renewal, Completion::Failed)] {
        let (answer, ()) = tokio::join!(command(&handle), async {
            let next = requests.recv().await.unwrap();
            next.reply.send(Err(error)).unwrap();
        });
        assert!(answer.is_err());
        events.recv().await.unwrap();
        let event = events.recv().await.unwrap().recorded().unwrap();
        let protocol::event::EventBody::Diagnostic { fact, .. } = event else { panic!() };
        assert!(
            matches!(*fact, Report::HelperCompleted { result, stage: Stage::Request, supply: None, .. } if result == expected)
        );
    }
}
