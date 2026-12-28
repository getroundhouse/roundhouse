#![cfg(test)]

use std::net::Ipv4Addr;
use std::sync::Arc;

use agents::testing::Process;
use hub::WorkerLinkV7;
use hub_endpoint::HubEndpoint;
use protocol::model::{RunId, SessionId, SessionStatus, WorkspaceId};
use protocol::worker::ToolsToken;
use protocol::worker::connection::StopOutcome;
use rrpc::Error;
use serde_json::json;
use test_hub::TestHub;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::worker_seven::{BUILD, Running, WITHIN, accept, listen, next, start, ticket, within};

struct Example {
    dir: tempfile::TempDir,
    test: TestHub,
    workspace: WorkspaceId,
    chat: SessionId,
}

impl Example {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("helpers")).unwrap();
        let test = TestHub::new();
        let workspace = test.workspace(&test.project("example"), "alder");
        let chat = test.chat(&workspace, SessionStatus::Idle, vec![]);
        test.update_hub_settings(|settings| settings.computer_on = Some(true));
        Self { dir, test, workspace, chat }
    }

    async fn dial(&self, listener: &HubEndpoint) -> (Running, WorkerLinkV7) {
        let hub = self.test.hub();
        let instance = self.test.workspace_record(&self.workspace).instance_id;
        let given = ticket(hub, listener, &instance).await;
        let mut worker = start(given, self.dir.path(), BUILD).await;
        let link = accept(hub, listener).await.unwrap();
        next(&mut worker.connected).await;
        (worker, link)
    }

    fn recorded(&self) -> Option<u16> {
        self.test.hub().store().tools_port(&self.workspace).unwrap()
    }
}

async fn post(port: u16, path: &str, token: &ToolsToken, host: &str, extra: &str) -> String {
    let params = json!({"name":"open_app","arguments":{"app":"Notes"}});
    let body = protocol::fixtures::mcp::request("tools/call", &params);
    let headers = format!(
        "POST {path} HTTP/1.1\r\nHost: {host}:{port}\r\n{extra}Authorization: Bearer {}\r\n\
         MCP-Protocol-Version: {}\r\nMcp-Method: tools/call\r\nMcp-Name: open_app\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        token.as_str(),
        protocol::mcp::VERSION,
        body.len()
    );
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
    // A refusal can close the socket before a second write. Only the computer's route is ever sent a body here.
    let mut request = headers.into_bytes();
    if path == "/computer" {
        request.extend_from_slice(&body);
    }
    stream.write_all(&request).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert!(!answer.contains(token.as_str()));
    answer
}

async fn computer(port: u16, token: &ToolsToken) -> String {
    post(port, "/computer", token, "127.0.0.1", "").await
}

async fn closed(port: u16) {
    waiting::task::until_ok_async(WITHIN, || async {
        match TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await {
            Ok(_) => Err("the worker is still listening"),
            Err(_) => Ok(()),
        }
    })
    .await;
}

#[test]
fn only_the_current_launch_can_use_the_computer_on_the_workers_port() {
    let e = Example::new();
    within(async {
        let hub = e.test.hub();
        let listener = listen(e.dir.path()).await;
        let (mut worker, link) = e.dial(&listener).await;
        let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let preferred = occupied.local_addr().unwrap().port();
        hub.store().set_tools_port(&e.workspace, preferred).unwrap();
        let (port, session) = link.tools_for(&e.workspace, &e.chat).await.unwrap();
        let port = port.get();
        assert_ne!(port, preferred);
        assert_eq!(e.recorded(), Some(port));
        let run = RunId::new(41);
        let launch = || worker.tools.launch(session.clone(), e.chat.clone(), run, Arc::new(Process::default()));
        let (old, lease) = launch();
        drop(lease);
        let (token, current) = launch();
        assert_ne!(old, token);
        assert!(computer(port, &old).await.starts_with("HTTP/1.1 401"));
        assert!(computer(port, &session).await.starts_with("HTTP/1.1 401"));
        for path in ["/mcp", "/browser", "/tool-servers/test"] {
            assert!(post(port, path, &token, "localhost", "").await.starts_with("HTTP/1.1 401"));
        }
        for (host, extra) in [("foreign.invalid", ""), ("localhost", "Origin: https://foreign.invalid\r\n")] {
            assert!(post(port, "/computer", &token, host, extra).await.starts_with("HTTP/1.1 403"));
        }

        e.test.runs_over(&link, &e.chat, run).await;
        assert!(computer(port, &token).await.contains("Opened Notes"));

        drop(link);
        let again = accept(hub, &listener).await.unwrap();
        next(&mut worker.connected).await;
        assert!(computer(port, &token).await.contains("couldn't confirm this chat's run"));
        e.test.runs_over(&again, &e.chat, run).await;
        assert!(computer(port, &token).await.contains("Opened Notes"));
        drop(current);
        assert_eq!(again.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        closed(port).await;
        waiting::task::until(WITHIN, "helper exit", || {
            std::fs::read_dir(e.dir.path().join("helpers")).unwrap().next().is_none()
        })
        .await;
        listener.close().await;
    });
}

#[test]
fn competing_chats_share_the_listener_and_only_the_same_chat_recovers_its_token() {
    let e = Example::new();
    let second = e.test.chat(&e.workspace, SessionStatus::Idle, vec![]);
    let other = e.test.workspace(&e.test.project("other"), "oak");
    let unrelated = e.test.chat(&other, SessionStatus::Idle, vec![]);
    within(async {
        let hub = e.test.hub();
        let listener = listen(e.dir.path()).await;
        let (mut worker, link) = e.dial(&listener).await;
        for (workspace, chat) in [(&other, &unrelated), (&other, &e.chat), (&e.workspace, &unrelated)] {
            assert_eq!(link.tools_for(workspace, chat).await, Err(Error::Unauthorized));
        }
        assert_eq!(e.recorded(), None);
        assert_eq!(hub.store().tools_port(&other).unwrap(), None);
        let previous = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let preferred = previous.local_addr().unwrap().port();
        hub.store().set_tools_port(&e.workspace, preferred).unwrap();
        drop(previous);

        let (one, two, also) = tokio::join!(
            link.tools_for(&e.workspace, &e.chat),
            link.tools_for(&e.workspace, &second),
            link.tools_for(&e.workspace, &e.chat),
        );
        let first = one.unwrap();
        let (port, token) = two.unwrap();
        assert_eq!(first, also.unwrap());
        assert_eq!(first.0, port);
        assert_ne!(first.1, token);
        assert_eq!(port.get(), preferred);
        assert_eq!(e.recorded(), Some(port.get()));
        assert_eq!(hub.store().tools_token(&second, &ToolsToken::new("unused")).unwrap(), token);

        drop(link);
        let again = accept(hub, &listener).await.unwrap();
        next(&mut worker.connected).await;
        assert_eq!(again.tools_for(&e.workspace, &e.chat).await.unwrap(), first);
        let mut held = TcpStream::connect((Ipv4Addr::LOCALHOST, port.get())).await.unwrap();
        held.write_all(b"POST /computer HTTP/1.1\r\n").await.unwrap();
        worker.task.abort();
        assert!(worker.task.await.unwrap_err().is_cancelled());
        closed(port.get()).await;
        assert!(held.read_u8().await.is_err());
        again.closed().await;
        listener.close().await;
    });
}

#[test]
fn a_disconnect_before_the_first_answer_keeps_the_listener_but_doesnt_write_a_port_or_issue_a_token() {
    let e = Example::new();
    within(async {
        let hub = e.test.hub();
        let listener = listen(e.dir.path()).await;
        let (mut worker, original) = e.dial(&listener).await;
        let bound = worker.connected.borrow().as_ref().unwrap().disconnect_before_listen_reply();
        assert_eq!(original.tools_for(&e.workspace, &e.chat).await, Err(Error::Disconnected));
        let port = bound.await.unwrap();
        assert_eq!(e.recorded(), None);
        let link = accept(hub, &listener).await.unwrap();
        next(&mut worker.connected).await;
        let (served, _hold) = link.pause_listen_reply();
        tokio::select! {
            answer = served => assert_eq!(answer.unwrap(), port),
            _ = link.tools_for(&e.workspace, &e.chat) => panic!("the reply was held"),
        }
        assert_eq!(e.recorded(), None);
        let kept = ToolsToken::new("first");
        assert_eq!(hub.store().tools_token(&e.chat, &kept).unwrap(), kept);

        let (again, token) = link.tools_for(&e.workspace, &e.chat).await.unwrap();
        assert_eq!(again.get(), port);
        assert_eq!(token, kept);
        assert_eq!(e.recorded(), Some(port));
        hub.store().forget_dialing_worker(link.instance()).unwrap();
        assert_eq!(link.tools_for(&e.workspace, &e.chat).await, Err(Error::Unauthorized));
        drop(link);
        assert!(accept(hub, &listener).await.is_none());
        assert_eq!(worker.task.await.unwrap().unwrap_err().kind(), std::io::ErrorKind::PermissionDenied);
        closed(port).await;
        listener.close().await;
    });
}

#[test]
fn a_chat_closed_or_a_key_revoked_during_listen_gets_no_token_or_port() {
    let e = Example::new();
    within(async {
        let hub = e.test.hub();
        let listener = listen(e.dir.path()).await;
        let (worker, link) = e.dial(&listener).await;
        let chat = hub.scheduled_session(&e.chat).await.unwrap();
        for close_chat in [true, false] {
            let (served, resume) = link.pause_listen_reply();
            let mut late = std::pin::pin!(link.tools_for(&e.workspace, &e.chat));
            tokio::select! {
                port = served => { port.unwrap(); }
                _ = &mut late => panic!("the reply was held"),
            }
            if close_chat {
                chat.close().await.unwrap();
            } else {
                hub.store().forget_dialing_worker(link.instance()).unwrap();
            }
            resume.send(()).unwrap();
            assert_eq!(late.await, Err(Error::Unauthorized));
            assert_eq!(e.recorded(), None);
            if close_chat {
                chat.reopen().await.unwrap();
            }
        }
        let kept = ToolsToken::new("first");
        assert_eq!(hub.store().tools_token(&e.chat, &kept).unwrap(), kept);
        drop(link);
        assert!(accept(hub, &listener).await.is_none());
        assert!(worker.task.await.unwrap().is_err());
        listener.close().await;
    });
}

#[test]
fn a_late_answer_cannot_overwrite_the_replacement_workers_port_or_authorize_the_old_chat() {
    let e = Example::new();
    let dir = tempfile::tempdir().unwrap();
    let second = e.test.chat(&e.workspace, SessionStatus::Idle, vec![]);
    within(async {
        let hub = e.test.hub();
        let listener = listen(e.dir.path()).await;
        let (worker, link) = e.dial(&listener).await;
        let given = ticket(hub, &listener, link.instance()).await;
        let (served, resume) = link.pause_listen_reply();
        let mut late = std::pin::pin!(link.tools_for(&e.workspace, &e.chat));
        let port = tokio::select! {
            port = served => port.unwrap(),
            _ = &mut late => panic!("the reply was held"),
        };
        let replacement = start(given, dir.path(), BUILD).await;
        let newer = accept(hub, &listener).await.unwrap();
        assert_eq!(newer.instance(), link.instance());
        let (new, _) = newer.tools_for(&e.workspace, &second).await.unwrap();
        assert_ne!(port, new.get());
        resume.send(()).unwrap();
        assert_eq!(late.await, Err(Error::Disconnected));
        assert_eq!(link.tools_for(&e.workspace, &e.chat).await, Err(Error::Unauthorized));
        assert_eq!(e.recorded(), Some(new.get()));
        let kept = ToolsToken::new("first");
        assert_eq!(hub.store().tools_token(&e.chat, &kept).unwrap(), kept);

        assert!(accept(hub, &listener).await.is_none());
        assert!(worker.task.await.unwrap().is_err());
        closed(port).await;
        assert_eq!(newer.shutdown().await, Ok(StopOutcome::Stopping));
        replacement.task.await.unwrap().unwrap();
        closed(new.get()).await;
        listener.close().await;
    });
}

#[test]
fn a_redial_with_the_same_key_also_fences_a_delayed_port_write() {
    let e = Example::new();
    within(async {
        let hub = e.test.hub();
        let listener = listen(e.dir.path()).await;
        let (worker, link) = e.dial(&listener).await;
        let given = ticket(hub, &listener, link.instance()).await;
        let (served, resume) = link.pause_listen_reply();
        let mut late = std::pin::pin!(link.tools_for(&e.workspace, &e.chat));
        let port = tokio::select! {
            port = served => port.unwrap(),
            _ = &mut late => panic!("the reply was held"),
        };
        let (admitted, current) = tokio::join!(worker.endpoint.dial_admitted_v7(&given.secret), accept(hub, &listener));
        let (instance, _wire) = admitted.unwrap();
        assert_eq!(&instance, link.instance());
        let current = current.unwrap();
        resume.send(()).unwrap();
        assert_eq!(late.await, Err(Error::Disconnected));
        assert_eq!(e.recorded(), None);
        let kept = ToolsToken::new("first");
        assert_eq!(hub.store().tools_token(&e.chat, &kept).unwrap(), kept);

        drop(current);
        let again = accept(hub, &listener).await.unwrap();
        let (actual, token) = again.tools_for(&e.workspace, &e.chat).await.unwrap();
        assert_eq!(actual.get(), port);
        assert_eq!(token, kept);
        assert_eq!(again.shutdown().await, Ok(StopOutcome::Stopping));
        worker.task.await.unwrap().unwrap();
        listener.close().await;
    });
}
