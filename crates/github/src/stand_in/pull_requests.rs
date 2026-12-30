//! Answers made from pull requests a test sets, for a hub that reads them when it likes, which a script of answers in
//! turn can't follow.

use std::collections::BTreeMap;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};

use super::stacks_and_checks::{Checked, stacked};
use super::{Answer, Gate, Repositories};

/// Of example/project. One a test hasn't set isn't there.
#[derive(Clone, Default)]
pub struct PullRequests(Arc<Mutex<Set>>);

#[derive(Default)]
struct Set {
    states: BTreeMap<u64, PullRequestState>,
    /// `branch` unless a test says another.
    from: BTreeMap<u64, String>,
    /// `head-` and the number unless a test says another.
    heads: BTreeMap<u64, String>,
    /// In place of the one check its state gives.
    checks: BTreeMap<u64, Checked>,
    /// Each lowest first.
    stacks: Vec<Vec<u64>>,
    held: Option<Gate>,
    failing: bool,
    hidden: bool,
    /// `None` leaves most of it.
    remaining: Option<u32>,
    renamed: Option<String>,
    deleted: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PullRequestState {
    /// Open, with its one check, `checks`, which `main` requires, still running.
    Open,
    /// Open, with that check passed.
    Passed,
    /// Open, with that check failed.
    Failed,
    /// A job failed before GitHub created the required summary job.
    JobFailed,
    /// Open, with two runs of its workflow from the same second. The older, which GitHub cancelled, has `checks` failed
    /// and `build` and `test` cancelled, and the newer only `build`, running.
    Replaced,
    /// A draft, with its check still running.
    Draft,
    /// Its check passed, and in the merge queue, waiting on the checks the queue runs.
    Queued,
    /// Open, with its check passed, and conflicts with `main`.
    Conflicting,
    Merged,
    Closed,
}

impl PullRequestState {
    fn state(self) -> &'static str {
        match self {
            Self::Merged => "MERGED",
            Self::Closed => "CLOSED",
            Self::Open
            | Self::Passed
            | Self::Failed
            | Self::JobFailed
            | Self::Replaced
            | Self::Draft
            | Self::Queued
            | Self::Conflicting => "OPEN",
        }
    }

    fn json(self, number: u64, head: &str) -> Value {
        let mut pr =
            pull_request(number, !matches!(self, Self::Open | Self::Failed | Self::Replaced | Self::Draft), head);
        match self {
            Self::Open | Self::Passed => {}
            Self::Failed | Self::JobFailed => {
                let check = &mut pr["statusCheckRollup"]["contexts"]["nodes"][0];
                (check["status"], check["conclusion"]) = (json!("COMPLETED"), json!("FAILURE"));
                if self == Self::JobFailed {
                    (check["name"], check["isRequired"]) = (json!("test"), json!(false));
                }
                pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] = json!("FAILURE");
                pr["mergeStateStatus"] = json!("BLOCKED");
            }
            Self::Replaced => {
                let job = |name: &str, run: u64, status: &str, conclusion: Value| {
                    let mut job = check(head, false, run);
                    (job["name"], job["status"], job["conclusion"]) = (json!(name), json!(status), conclusion);
                    (job["isRequired"], job["startedAt"]) =
                        (json!(name == "checks"), json!(format!("2026-01-01T00:00:0{run}Z")));
                    job
                };
                pr["statusCheckRollup"]["contexts"]["nodes"] = json!([
                    job("build", 1, "COMPLETED", json!("CANCELLED")),
                    job("test", 1, "COMPLETED", json!("CANCELLED")),
                    job("checks", 1, "COMPLETED", json!("FAILURE")),
                    job("build", 2, "IN_PROGRESS", Value::Null),
                ]);
            }
            Self::Draft => (pr["isDraft"], pr["mergeStateStatus"]) = (json!(true), json!("DRAFT")),
            Self::Queued => pr["mergeQueueEntry"] = json!({"state": "AWAITING_CHECKS"}),
            Self::Conflicting => (pr["mergeStateStatus"], pr["mergeable"]) = (json!("DIRTY"), json!("CONFLICTING")),
            Self::Closed | Self::Merged => {
                (pr["state"], pr["mergeStateStatus"]) = (json!(self.state()), json!("UNKNOWN"));
            }
        }
        pr
    }
}

impl PullRequests {
    pub fn set(&self, number: u64, state: PullRequestState) {
        self.0.lock().states.insert(number, state);
    }

    pub fn set_from(&self, number: u64, state: PullRequestState, branch: &str) {
        let mut set = self.0.lock();
        set.states.insert(number, state);
        set.from.insert(number, branch.to_string());
    }

    pub fn set_at(&self, number: u64, state: PullRequestState, branch: &str, head: &str) {
        let mut set = self.0.lock();
        set.states.insert(number, state);
        set.from.insert(number, branch.to_string());
        set.heads.insert(number, head.to_string());
    }

    /// Its checks, in place of the one its state gives: this many required checks passed, failed and still running.
    pub fn set_checks(&self, number: u64, passed: usize, failed: usize, running: usize) {
        self.0.lock().checks.insert(number, Checked { passed, failed, running });
    }

    /// Puts these in one stack onto `main`, lowest first, as GitHub's stacked pull requests are.
    pub fn stack(&self, numbers: &[u64]) {
        self.0.lock().stacks.push(numbers.to_vec());
    }

    /// Takes every pull request out of the stack it was put in, as when each is retargeted onto `main`.
    pub fn unstack(&self) {
        self.0.lock().stacks.clear();
    }

    /// Its pull requests are then found only by its name, as once GitHub deletes it as its pull request merges.
    /// GitHub no longer has `number`, as for one it deleted, so it answers that there's none.
    pub fn remove(&self, number: u64) {
        self.0.lock().states.remove(&number);
    }

    pub fn delete_branch(&self, branch: &str) {
        self.0.lock().deleted.push(branch.to_string());
    }

    /// Every read fails with a 503 while `failing`.
    pub fn fail(&self, failing: bool) {
        self.0.lock().failing = failing;
    }

    pub fn hide(&self, hidden: bool) {
        self.0.lock().hidden = hidden;
    }

    /// It's then found only by that name, and its pull requests say they're of it.
    pub fn rename(&self, repository: &str) {
        self.0.lock().renamed = Some(repository.to_string());
    }

    /// The pull requests' repository, with GitHub's ID `R_project`, hidden while they are, for a read of repositories
    /// when a test sets none.
    pub(super) fn repositories(&self) -> Repositories {
        let set = self.0.lock();
        let repositories = Repositories::default();
        repositories.set("R_project", set.named());
        repositories.hide("R_project", set.hidden);
        repositories
    }

    /// Each answer says `remaining` of 5,000 is left.
    pub fn leave(&self, remaining: u32) {
        self.0.lock().remaining = Some(remaining);
    }

    /// Holds every read back until [`PullRequests::release`], answering as they were when asked.
    pub fn hold(&self) {
        self.0.lock().held = Some(Gate::closed());
    }

    pub fn release(&self) {
        if let Some(gate) = self.0.lock().held.take() {
            gate.open();
        }
    }

    /// Every repository asked of is example/project, by any name until it's renamed.
    pub(super) fn answer(&self, body: &str) -> Answer {
        let asked: Value = serde_json::from_str(body).unwrap_or_default();
        let query = asked["query"].as_str().unwrap_or_default();
        let set = self.0.lock();
        if set.failing {
            return Answer::status(503, Vec::new());
        }
        let (mut data, mut errors) = (json!({}), Vec::new());
        for (alias, asks) in aliased(query, ": repository(") {
            if !set.shows(asks) {
                errors.push(unseen(alias));
                data[alias] = Value::Null;
                continue;
            }
            let mut parts = Vec::new();
            for (part, number) in aliased(asks, ": pullRequest(number:") {
                let number: u64 = number.split(')').next().and_then(|n| n.parse().ok()).unwrap_or_default();
                let pr = if let Some(pr) = set.pull_request(number) {
                    pr
                } else {
                    errors.push(
                        json!({"type":"NOT_FOUND","path":[alias,part],"message":"Could not resolve to a PullRequest."}),
                    );
                    Value::Null
                };
                parts.push((part.to_string(), pr));
            }
            for (part, asked) in aliased(asks, ": ref(") {
                let branch = asked.strip_prefix("qualifiedName:").and_then(|asked| asked.split(')').next());
                let branch: String = branch.and_then(|branch| serde_json::from_str(branch).ok()).unwrap_or_default();
                let branch = branch.strip_prefix("refs/heads/").unwrap_or_default();
                // A branch's pull requests are asked for of the branch itself, and `main`'s rules of `main`.
                let answer =
                    match (asked.contains("associatedPullRequests"), set.deleted.iter().any(|gone| gone == branch)) {
                        (false, _) => rules(),
                        (true, true) => Value::Null,
                        (true, false) => json!({ "associatedPullRequests": set.heads(branch) }),
                    };
                parts.push((part.to_string(), answer));
            }
            for (part, branch) in aliased(asks, ": pullRequests(headRefName:") {
                let branch: String =
                    serde_json::from_str(branch.split(',').next().unwrap_or_default()).unwrap_or_default();
                parts.push((part.to_string(), set.heads(&branch)));
            }
            data[alias] = repository(set.named(), &parts);
        }
        let mut answer = answered(data);
        if let Answer::With { body, .. } = &mut answer {
            let mut with: Value = serde_json::from_str(body).unwrap_or_default();
            if !errors.is_empty() {
                with["errors"] = json!(errors);
            }
            if let Some(remaining) = set.remaining {
                with["data"]["rateLimit"]["remaining"] = json!(remaining);
            }
            *body = with.to_string();
        }
        match &set.held {
            Some(gate) => Answer::After(gate.clone(), Box::new(answer)),
            None => answer,
        }
    }
}

impl Set {
    fn shows(&self, asked: &str) -> bool {
        let quoted: Vec<&str> = asked.split(')').next().unwrap_or_default().split('"').skip(1).step_by(2).collect();
        let asked_of = quoted.join("/");
        !self.hidden && self.renamed.as_ref().is_none_or(|renamed| asked_of.eq_ignore_ascii_case(renamed))
    }

    fn named(&self) -> &str {
        self.renamed.as_deref().unwrap_or("example/project")
    }

    fn pull_request(&self, number: u64) -> Option<Value> {
        let mut pr = self.unstacked(number)?;
        if let Some(stack) = self.stacks.iter().find(|stack| stack.contains(&number)) {
            stacked(&mut pr, number, stack, |entry| self.unstacked(entry));
        }
        Some(pr)
    }

    fn unstacked(&self, number: u64) -> Option<Value> {
        let head = self.head(number);
        let mut pr = self.states.get(&number)?.json(number, &head);
        pr["url"] = json!(format!("https://github.com/{}/pull/{number}", self.named()));
        if let Some(checked) = self.checks.get(&number) {
            checked.put_in(&mut pr, &head);
        }
        Some(pr)
    }

    fn head(&self, number: u64) -> String {
        self.heads.get(&number).cloned().unwrap_or_else(|| format!("head-{number}"))
    }

    /// Newest first.
    fn heads(&self, branch: &str) -> Value {
        let nodes: Vec<Value> = self
            .states
            .iter()
            .rev()
            .filter(|(number, _)| self.from.get(number).map_or("branch", String::as_str) == branch)
            .map(|(number, state)| {
                let state = state.state();
                json!({"number": number, "url": format!("https://github.com/{}/pull/{number}",self.named()),
                    "state": state, "headRefOid": self.head(*number),
                    "headRepository": {"nameWithOwner": self.named()},
                    "baseRepository": {"nameWithOwner": self.named()}})
            })
            .collect();
        json!({ "nodes": nodes })
    }
}

fn unseen(alias: &str) -> Value {
    let message = "Could not resolve to a Repository with the name asked for.";
    json!({"type": "NOT_FOUND", "path": [alias], "message": message})
}

/// Each alias before `marker` in `query`, with what follows it up to the next, as `r0: repository(` names a repository
/// and what's asked of it.
pub(super) fn aliased<'a>(query: &'a str, marker: &str) -> Vec<(&'a str, &'a str)> {
    let starts: Vec<usize> = query.match_indices(marker).map(|(at, _)| at).collect();
    starts
        .iter()
        .enumerate()
        .map(|(index, &at)| {
            let alias = query[..at].rsplit(char::is_whitespace).next().unwrap_or_default();
            let end = starts.get(index + 1).copied().unwrap_or(query.len());
            (alias, &query[at + marker.len()..end])
        })
        .collect()
}

fn rules() -> Value {
    json!({"branchProtectionRule":null,"refUpdateRule":null,"rules":{"nodes":[{"type":"REQUIRED_STATUS_CHECKS",
        "repositoryRuleset":{"enforcement":"ACTIVE"},"parameters":{"requiredStatusChecks":[{"context":"checks","integrationId":1}]}}],
        "pageInfo":{"hasNextPage":false,"endCursor":null}}})
}

impl Answer {
    /// A read of one open pull request in no stack: it with its checks, then it again with `main`'s rules, which
    /// require `checks`. `passed` says whether `checks` passed or is still running.
    pub fn pull_request_read(number: u64, passed: bool) -> Vec<Answer> {
        Self::pull_requests_read(&[(number, passed)])
    }

    /// The same, for as many asks read together.
    pub fn pull_requests_read(asked: &[(u64, bool)]) -> Vec<Answer> {
        let rules = rules();
        let (mut looked, mut confirmed) = (json!({}), json!({}));
        for (at, (number, passed)) in asked.iter().enumerate() {
            let pr = pull_request(*number, *passed, &format!("head-{number}"));
            looked[format!("r{at}")] = repository("example/project", &[(format!("p{number}"), pr.clone())]);
            let parts = [("b0".to_string(), rules.clone()), (format!("v{number}"), pr)];
            confirmed[format!("r{at}")] = repository("example/project", &parts);
        }
        vec![answered(looked), answered(confirmed)]
    }
}

fn repository(named: &str, parts: &[(String, Value)]) -> Value {
    let mut repository = json!({"nameWithOwner": named, "url": format!("https://github.com/{named}")});
    for (alias, part) in parts {
        repository[alias] = part.clone();
    }
    repository
}

pub(super) fn answered(mut data: Value) -> Answer {
    data["rateLimit"] = json!({"cost":1,"limit":5000,"remaining":4900,"resetAt":"2099-01-01T00:00:00Z"});
    Answer::json(&json!({ "data": data }))
}

pub(super) fn check(head: &str, passed: bool, run: u64) -> Value {
    json!({"__typename":"CheckRun","name":"checks","url":null,"isRequired":true,
        "status":if passed {"COMPLETED"} else {"IN_PROGRESS"},"conclusion":if passed {json!("SUCCESS")} else {Value::Null},
        "startedAt":"2026-01-01T00:00:00Z","checkSuite":{"createdAt":"2026-01-01T00:00:00Z","commit":{"oid":head},
        "app":{"databaseId":1},"workflowRun":{"runNumber":run,"workflow":{"id":"workflow"}}}})
}

fn pull_request(number: u64, passed: bool, head: &str) -> Value {
    let check = check(head, passed, 1);
    json!({"number":number,"url":format!("https://github.com/example/project/pull/{number}"),"title":format!("Change {number}"),
        "state":"OPEN","isDraft":false,"headRefOid":head,"baseRefOid":"base","baseRefName":"main","headRefName":"branch",
        "mergeStateStatus":"CLEAN","mergeable":"MERGEABLE","reviewDecision":null,"potentialMergeCommit":null,
        "mergeQueueEntry":null,"reviews":{"nodes":[]},"timelineItems":{"nodes":[]},"stackEntry":null,"stack":null,
        "createdAt":"2026-01-01T00:00:00Z","author":{"login":"ada"},"comments":{"totalCount":0},"bodyText":"",
        "labels":{"nodes":[]},"additions":1,"deletions":0,
        "commits":{"nodes":[{"commit":{"statusCheckRollup":{"state":if passed {"SUCCESS"} else {"PENDING"}}}}]},
        "statusCheckRollup":{"commit":{"oid":head},"contexts":{"nodes":[check],"pageInfo":{"hasNextPage":false,"endCursor":null}}}})
}
