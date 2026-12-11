//! Nothing a [`TestHub`] starts outlives it. Alone in its binary, so no other test's hub shares the runtime it counts
//! tasks on.
#![cfg(test)]

use std::any::Any;
use std::io::Write as _;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use protocol::client::ClientRequest;
use protocol::client::subscriptions::Follow;
use protocol::model::SessionStatus;
use protocol::terminal::TerminalSize;
use protocol::worker::WorkerRequest;
use test_hub::{GithubAnswer, GithubScript, TestHub, live_tasks};

const WAIT: Duration = Duration::from_secs(10);
const ROUNDS: usize = 7;

/// How far the hub has got with a turn when it goes.
#[derive(Clone, Copy, Debug)]
enum Stage {
    /// Its worker may or may not have started.
    Prompted,
    /// Its worker hasn't answered the hub's hello.
    Greeting,
    /// As [`Stage::Greeting`], with only the chat starting the worker, so the start is dropped with the chat partway
    /// through the hello.
    ChatGreeting,
    /// Its turn waits on a gate, a client follows the chat, the workspace's changes and a terminal, and the wire holds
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
    let workspace = hub.workspace(&hub.repo("aspen"), "elm");
    let chat = hub.chat(&workspace, SessionStatus::Idle, Vec::new());
    let client = hub.connect("test").unwrap();
    let following = client.follow(Follow::Hub).unwrap();

    let stand_in = hub.github().stand_in().unwrap();
    let github: SocketAddr = stand_in.api().trim_start_matches("http://").parse().unwrap();
    let mut asked = TcpStream::connect(github).unwrap();
    asked.write_all(b"GET /user HTTP/1.1\r\nauthorization: Bearer held\r\n\r\n").unwrap();
    waiting::thread::until(WAIT, "GitHub to be asked", || !stand_in.asked().is_empty());

    let gate = hub.gate();
    hub.queue_turn(move |mut turn| {
        let gate = gate.clone();
        async move {
            turn.wait(&gate).await;
        }
    });
    if matches!(stage, Stage::ChatGreeting) {
        // Titled already, so no title is made from the prompt, which would start the worker too.
        client.workspace_rename(&workspace, "elm").unwrap();
        client.session_rename(&chat, "wait").unwrap();
    }
    let greeting = matches!(stage, Stage::Greeting | Stage::ChatGreeting)
        .then(|| hub.hold_worker(|request| matches!(request, WorkerRequest::Hello(_))));
    client.session_prompt(&chat, "wait", None).unwrap();
    let mut held: Vec<Box<dyn Any>> = vec![Box::new(client), Box::new(following), Box::new(asked)];
    match stage {
        Stage::Prompted => {}
        Stage::Greeting | Stage::ChatGreeting => {
            let greeting = greeting.unwrap();
            waiting::thread::until(WAIT, "the worker's hello to be held", || greeting.runs() > 0);
            return Busy { hub, github, worker: Some(Box::new(greeting)), held };
        }
        Stage::AtWork => {
            let workers = hub.agent();
            waiting::thread::until(WAIT, "the turn to start", || !workers.started_specs().is_empty());
            let terminal = hub.terminal(&workspace, TerminalSize { cols: 80, rows: 24 }, b"shown");
            for follow in [
                Follow::Session { id: chat, from: None },
                Follow::Workspace { id: workspace },
                Follow::Terminal { id: terminal },
            ] {
                held.push(Box::new(held_client(&hub, follow)));
            }
            // Both connect before a reply is held, since the hub's reply to a client's hello would be held too.
            let (asking, listing) = (hub.connect("held").unwrap(), hub.connect("held").unwrap());
            let request = hub.wire().hold(|asked| matches!(asked, ClientRequest::RepoList));
            held.push(Box::new(std::thread::spawn(move || listing.repo_list().is_err())));
            waiting::thread::until(WAIT, "a request to be held", || request.held() > 0);
            hub.wire().held_replies.hold();
            held.push(Box::new(std::thread::spawn(move || asking.hub_status().is_err())));
            waiting::thread::until(WAIT, "a reply to be held", || hub.wire().held_replies.held() > 0);
        }
    }
    Busy { hub, github, worker: None, held }
}

/// A separate client for each, so what each is sent can't hold back what the others are.
fn held_client(hub: &TestHub, follow: Follow) -> impl Any {
    let client = hub.connect("test").unwrap();
    let following = client.follow(follow).unwrap();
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

            waiting::thread::until_ok(WAIT, || match live_tasks() {
                live if live == before => Ok(()),
                live => Err(format!(
                    "{live} tasks alive after a hub {stage:?} in round {round} went, where {before} were before it"
                )),
            });
            waiting::thread::until(WAIT, "GitHub's port to be free", || TcpListener::bind(github).is_ok());
            // With it go the threads it started, such as the one that writes its cache file.
            waiting::thread::until(WAIT, "nothing to hold the hub", || gone.strong_count() == 0);
            drop(held);
        }
    }
}
