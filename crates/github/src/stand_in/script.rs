use std::collections::{HashMap, VecDeque};

use super::Answer;
use super::apps::{Installed, as_the_app, named, numbered};
use super::pull_requests::PullRequests;
use super::references::References;
use super::repositories::Repositories;

/// A call it has run out of answers for gets the last again.
#[derive(Default)]
pub struct Script {
    /// `GET /user`, by the token. Any other token is a 401.
    pub users: Vec<(&'static str, Answer)>,
    /// `POST /login/device/code`, in turn.
    pub codes: Vec<Answer>,
    /// `POST /login/oauth/access_token`, by the device code, in turn. Any other code is `incorrect_device_code`.
    pub polls: Vec<(&'static str, Vec<Answer>)>,
    /// Renewals at `POST /login/oauth/access_token`, by what renews the token, in turn. Any other is
    /// `bad_refresh_token`.
    pub renewals: Vec<(&'static str, Vec<Answer>)>,
    /// `POST /app-manifests/{code}/conversions`, by the code, each once. Any other, or one asked again, is a 404.
    pub conversions: Vec<(&'static str, Answer)>,
    /// `GET /users/{name}`, by the name, such as `ada-roundhouse[bot]`. Any other is a 404.
    pub named: Vec<(&'static str, Answer)>,
    /// `GET /user/{number}` with no login, by the number, in turn. Any other number is a 404, and any asked with a
    /// login a 401.
    pub numbered: Vec<(u64, Vec<Answer>)>,
    /// `GET /app`, in turn, to a JWT as `installations` takes one. With none, it's a 404.
    pub apps: Vec<Answer>,
    /// `GET /app/installations`, in turn, to a JWT signed with [`MADE_UP_APP_KEY`](super::MADE_UP_APP_KEY) that hasn't
    /// ended. Any other JWT is a 401.
    pub installations: Vec<Answer>,
    /// Answers `GET /app/installations` in place of `installations`, from these as they are when asked, for a hub that
    /// looks when it likes.
    pub installed: Option<Installed>,
    /// `POST /app/installations/{id}/access_tokens`, by the installation, in turn, to a JWT as `installations` takes
    /// one. Any other installation is a 404.
    pub minted: Vec<(u64, Vec<Answer>)>,
    /// `git push`'s first request, by the repository, such as `cli/cli`, in turn, whatever the credential. Any other
    /// is a 404.
    pub pushes: Vec<(&'static str, Vec<Answer>)>,
    /// `POST /graphql`, in turn, whatever it asks.
    pub graphql: Vec<Answer>,
    /// `POST /graphql` once `graphql` has none, answered from these as they are when asked.
    pub pull_requests: Option<PullRequests>,
    /// `POST /graphql` by issue or pull request number, once `graphql` has none, in place of `pull_requests`.
    pub references: Option<References>,
    /// `POST /graphql` for repositories, once `graphql` has none. Without them, the repository `pull_requests` are of
    /// is answered for, as `R_project`.
    pub repositories: Option<Repositories>,
}

pub(super) struct Answering {
    users: HashMap<&'static str, VecDeque<Answer>>,
    codes: VecDeque<Answer>,
    polls: HashMap<String, VecDeque<Answer>>,
    renewals: HashMap<String, VecDeque<Answer>>,
    pub(super) conversions: HashMap<String, Answer>,
    pub(super) named: HashMap<String, Answer>,
    pub(super) numbered: HashMap<u64, VecDeque<Answer>>,
    pub(super) apps: VecDeque<Answer>,
    pub(super) installations: VecDeque<Answer>,
    pub(super) installed: Option<Installed>,
    pub(super) minted: HashMap<u64, VecDeque<Answer>>,
    pushes: HashMap<&'static str, VecDeque<Answer>>,
    graphql: VecDeque<Answer>,
    pull_requests: Option<PullRequests>,
    references: Option<References>,
    repositories: Option<Repositories>,
}

impl Answering {
    pub(super) fn of(script: Script) -> Self {
        let in_turn = |(asked, answers): (&str, Vec<Answer>)| (asked.to_string(), answers.into());
        let mut users: HashMap<&'static str, VecDeque<Answer>> = HashMap::new();
        for (token, answer) in script.users {
            users.entry(token).or_default().push_back(answer);
        }
        Self {
            users,
            codes: script.codes.into(),
            polls: script.polls.into_iter().map(in_turn).collect(),
            renewals: script.renewals.into_iter().map(in_turn).collect(),
            conversions: script.conversions.into_iter().map(|(code, answer)| (code.to_string(), answer)).collect(),
            named: script.named.into_iter().map(|(name, answer)| (name.to_string(), answer)).collect(),
            numbered: script.numbered.into_iter().map(|(number, answers)| (number, answers.into())).collect(),
            apps: script.apps.into(),
            installations: script.installations.into(),
            installed: script.installed,
            minted: script.minted.into_iter().map(|(id, answers)| (id, answers.into())).collect(),
            pushes: script.pushes.into_iter().map(|(repository, answers)| (repository, answers.into())).collect(),
            graphql: script.graphql.into(),
            pull_requests: script.pull_requests,
            references: script.references,
            repositories: script.repositories,
        }
    }

    pub(super) fn next(answers: &mut VecDeque<Answer>) -> Option<Answer> {
        if answers.len() > 1 { answers.pop_front() } else { answers.front().cloned() }
    }
}

pub(super) fn chosen(answering: &mut Answering, head: &str, body: &str) -> Answer {
    if let Some(answer) =
        as_the_app(answering, head).or_else(|| named(answering, head)).or_else(|| numbered(answering, head))
    {
        return answer;
    }
    if head.starts_with("POST /graphql ") {
        let scripted = Answering::next(&mut answering.graphql);
        let made = || {
            if let Some(references) = &answering.references
                && body.contains(": issueOrPullRequest(")
            {
                return Some(references.answer(body));
            }
            if body.contains(" sshUrl ") || body.contains("viewer { id login organizations(") {
                let token = bearer(head);
                if let Some(repositories) = &answering.repositories {
                    return Some(repositories.answer(token, body));
                }
                // The repository its pull requests are of, so a hub links a project to it.
                if let Some(pull_requests) = &answering.pull_requests {
                    return Some(pull_requests.repositories().answer(token, body));
                }
            }
            answering.pull_requests.as_ref().map(|pull_requests| pull_requests.answer(body))
        };
        return scripted.or_else(made).unwrap_or_else(|| Answer::status(404, Vec::new()));
    }
    if head.starts_with("POST /login/device/code ") {
        return Answering::next(&mut answering.codes).unwrap_or_else(|| Answer::status(404, Vec::new()));
    }
    if head.starts_with("POST /login/oauth/access_token ") {
        let asked: serde_json::Value = serde_json::from_str(body).unwrap();
        if let Some(refresh) = asked["refresh_token"].as_str() {
            let renewals = answering.renewals.get_mut(refresh);
            return renewals
                .and_then(Answering::next)
                .unwrap_or_else(|| Answer::device_flow_error("bad_refresh_token"));
        }
        let device = asked["device_code"].as_str().unwrap_or_default();
        let polls = answering.polls.get_mut(device);
        return polls.and_then(Answering::next).unwrap_or_else(|| Answer::device_flow_error("incorrect_device_code"));
    }
    let request_line = head.lines().next().unwrap_or_default();
    if let Some(path) = request_line.strip_prefix("GET /")
        && let Some((repository, _)) = path.split_once(".git/info/refs?service=git-receive-pack ")
    {
        let answer = answering.pushes.get_mut(repository).and_then(Answering::next);
        return answer.unwrap_or_else(|| Answer::git_says(404, "Repository not found."));
    }
    answering.users.get_mut(bearer(head)).and_then(Answering::next).unwrap_or_else(|| Answer::status(401, Vec::new()))
}

fn bearer(head: &str) -> &str {
    head.lines().find_map(|line| line.strip_prefix("authorization: Bearer ")).unwrap_or_default()
}
