//! Nothing a [`TestHub`] starts outlives it. Alone in its binary, so no other test's hub shares the runtime it counts
//! tasks on.
#![cfg(test)]

use std::any::Any;
use std::io::Write as _;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;

use protocol::client::ClientRequest;
use protocol::client::subscriptions::Subject;
use protocol::terminal::TerminalSize;
use test_hub::{
    BuildAsked, GithubAnswer, GithubScript, TestHub, ToolServerGate, ToolServerScript, Turn, live_tasks, rename_chat,
    rename_workspace,
};

const ROUNDS: usize = 7;

/// How far the hub has got with a turn when it goes.
#[derive(Clone, Copy, Debug)]
enum Stage {
    /// Its worker may or may not have started.
    Prompted,
    /// Its worker hasn't said which build it is, the first thing the hub asks.
    Greeting,
    /// As [`Stage::Greeting`], with only the chat starting the worker, so the start is dropped with the chat partway
    /// through.
    ChatGreeting,
    /// Its turn waits on a gate, a client follows the workspace's changes and a terminal, and the wire holds
    /// a reply and a request back.
    AtWork,
}

/// A hub at work, with what the test holds of it.
struct Busy {
    hub: TestHub,
    /// Where its GitHub stand-in listens.
    github: SocketAddr,
    /// What holds the worker, to let go once the hub has gone.
    worker: Option<Box<dyn Any>>,
    /// The rest, to drop once nothing the hub started is left.
    held: Vec<Box<dyn Any>>,
}

/// A hub at work on everything that holds a task open: a client following its records, a call to GitHub that's never
/// answered, and a worker starting for a turn, as far as `stage`.
fn busy_hub(stage: Stage) -> Busy {
    let script = GithubScript { users: vec![("held", GithubAnswer::Never)], ..GithubScript::default() };
    let hub = TestHub::builder().scripted_agent().github_script(script).build();
    let workspace = hub.workspace(&hub.project("aspen"), "elm");
    let chat = hub.chat(&workspace, Turn::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let following = client.follow(Subject::Hub).unwrap();

    let stand_in = hub.github().stand_in().unwrap();
    let github: SocketAddr = stand_in.api().trim_start_matches("http://").parse().unwrap();
    let mut asked = TcpStream::connect(github).unwrap();
    asked.write_all(b"GET /user HTTP/1.1\r\nauthorization: Bearer held\r\n\r\n").unwrap();
    waiting::thread::wait("GitHub to be asked", || !stand_in.asked().is_empty());

    hub.hold_turn();
    if matches!(stage, Stage::ChatGreeting) {
        // Titled already, so no title is made from the prompt, which would start the worker too.
        let client = hub.connector_with_seven()(&"test".into()).unwrap();
        assert_eq!(client.send(rename_workspace(&workspace, "elm")).wait(), Ok(Ok(())));
        assert_eq!(client.send(rename_chat(&chat, "wait")).wait(), Ok(Ok(())));
    }
    let greeting = matches!(stage, Stage::Greeting | Stage::ChatGreeting).then(|| hub.hold_worker().of::<BuildAsked>());
    client.chat_prompt(&chat, "wait", None).unwrap();
    let mut held: Vec<Box<dyn Any>> = vec![Box::new(client), Box::new(following), Box::new(asked)];
    match stage {
        Stage::Prompted => {}
        Stage::Greeting | Stage::ChatGreeting => {
            let greeting = greeting.unwrap();
            waiting::thread::wait("the worker's first answer to be held", || greeting.runs() > 0);
            return Busy { hub, github, worker: Some(Box::new(greeting)), held };
        }
        Stage::AtWork => {
            held.push(Box::new(held_tool_request(&hub)));
            let workers = hub.agent();
            waiting::thread::wait("the turn to start", || !workers.started_specs().is_empty());
            let terminal = hub.terminal(&workspace, TerminalSize { cols: 80, rows: 24 }, b"shown");
            let copy = hub.connect("workspace").unwrap();
            let feed = client_core::RecordsFeed::start(&copy);
            let detail = feed.follow_workspace(&workspace);
            waiting::thread::wait("the workspace detail", || feed.snapshot().workspace_detail(&workspace).is_some());
            held.push(Box::new((copy, feed, detail)));
            held.push(Box::new(held_client(&hub, Subject::Terminal { id: terminal })));
            // Both connect before a reply is held, since the hub's reply to a client's hello would be held too.
            let connect = || hub.connector()(&"held".into()).unwrap();
            let (asking, listing) = (connect(), connect());
            let request = hub.wire().hold(|asked| matches!(asked, ClientRequest::WorkspaceFiles(_)));
            held.push(Box::new(std::thread::spawn(move || listing.workspace_files(&"w".into()).is_err())));
            waiting::thread::wait("a request to be held", || request.held() > 0);
            hub.wire().held_replies.hold();
            held.push(Box::new(std::thread::spawn(move || asking.hub_status().is_err())));
            waiting::thread::wait("a reply to be held", || hub.wire().held_replies.held() > 0);
        }
    }
    Busy { hub, github, worker: None, held }
}

/// Leave the client connected so both the listener and a pending reply have to end with the stand-in.
fn held_tool_request(hub: &TestHub) -> TcpStream {
    let server = TestHub::start_tool_server(ToolServerScript {
        metadata_after: Some(ToolServerGate::closed()),
        ..ToolServerScript::default()
    });
    let mut client = TcpStream::connect(server.server().host()).unwrap();
    client.write_all(b"GET /metadata HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
    waiting::thread::wait("the tool server to be asked", || !server.asked().is_empty());
    hub.keep_alive(server);
    client
}

/// A separate client for each, so what each is sent can't hold back what the others are.
fn held_client(hub: &TestHub, subject: Subject) -> impl Any {
    let client = hub.connect("test").unwrap();
    let following = client.follow(subject).unwrap();
    (client, following)
}

#[test]
fn dropping_a_hub_ends_every_task_it_started_and_frees_github_s_port() {
    let before = live_tasks();
    for round in 0..ROUNDS {
        for stage in [Stage::Prompted, Stage::Greeting, Stage::ChatGreeting, Stage::AtWork] {
            let Busy { hub, github, worker, held } = busy_hub(stage);
            let gone = Arc::downgrade(hub.hub());
            drop(hub);
            // The worker the test held answers into a link that's gone, and ends.
            drop(worker);

            waiting::thread::wait_ok(|| match live_tasks() {
                live if live == before => Ok(()),
                live => Err(format!(
                    "{live} tasks alive after a hub {stage:?} in round {round} went, where {before} were before it"
                )),
            });
            waiting::thread::wait("GitHub's port to be free", || TcpListener::bind(github).is_ok());
            // A client in this process shares the hub it calls.
            drop(held);
            // With it go the threads it started, such as the one that writes its cache file.
            waiting::thread::wait_ok(|| match gone.strong_count() {
                0 => Ok(()),
                held => Err(format!("{held} hold a hub {stage:?} in round {round}")),
            });
        }
    }
}
