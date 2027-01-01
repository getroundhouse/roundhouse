use protocol::comparison::{BaseChoices, Compared, LocalBase};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, ChecksRollup, LineCounts, Local, Observation, Observed, OwnPullRequest,
    ProjectId, RepoOrigin, RepoUrl, Rev, StackMember, WorkspaceId, WorktreeFiles,
};
use protocol::worker::{Compare, ReadBases};
use test_hub::{TestHub, WorkerAnswer};

use super::super::frame::CHANGES;
use super::super::screens::FOCUS;
use super::super::{patch, worktree};
use super::common::SELECT;
use super::{Screen, Step, worlds};

const TIP: Step = Step::Click("stack-179");
const PICK: Step = Step::Click("diff-base");
const BASE: Step = Step::Click("stack-176");
const ONE: Step = Step::WaitFor("file-crates/github/src/pull_requests.rs");
const CHECKS: Step = Step::WaitFor("file-apps/desktop/src/checks.rs");
const AWAY: Step = Step::MoveAway;
const LOCAL: &[Step] = &[SELECT, CHECKS, PICK, Step::WaitFor("update-main"), AWAY];
const BRANCHES: &[Step] = &[SELECT, CHECKS, PICK, Step::WaitFor("base-Workspace-checks-api"), AWAY];
const RANGE: &[Step] = &[SELECT, TIP, ONE, PICK, BASE, CHECKS, AWAY];

const fn sidebar(name: &'static str, hub: fn() -> TestHub, steps: &'static [Step]) -> Screen {
    Screen { name, hub: Some(hub), frame: CHANGES, steps }
}

pub(crate) const COMPARISON_SCREENS: &[Screen] = &[
    sidebar("changes-stack", || stack(180, 182), &[SELECT, CHECKS, Step::WaitFor("stack-checkout"), AWAY]),
    sidebar("changes-range", long_stack, RANGE),
    sidebar("changes-base-preview", long_stack, &[SELECT, TIP, ONE, PICK, Step::Point("stack-176")]),
    sidebar("changes-update", || picker(Repository::Behind), LOCAL),
    sidebar("changes-update-blocked", || picker(Repository::Diverged), LOCAL),
];

pub(super) const EXAMPLES: &[Screen] = &[
    sidebar("few-changes", || branch("origin/main", 3), &[SELECT, CHECKS, AWAY]),
    sidebar("stack-files", || branch("checks-api", FILES.len()), &[SELECT, CHECKS, AWAY]),
    sidebar("changes-choosing", long_stack, &[SELECT, TIP, ONE, PICK, Step::WaitFor("base-cancel"), AWAY]),
    sidebar("changes-range-inside", || stack(159, 178), RANGE),
    sidebar(
        "changes-range-tree",
        long_stack,
        &[SELECT, TIP, ONE, PICK, BASE, CHECKS, Step::Click("changes-layout"), AWAY],
    ),
    sidebar(
        "changes-range-all-files",
        long_stack,
        &[
            SELECT,
            TIP,
            ONE,
            PICK,
            BASE,
            CHECKS,
            Step::AllFiles,
            Step::Click("all-folder-crates"),
            Step::Click("all-folder-crates/protocol"),
            Step::Click("all-folder-crates/protocol/src"),
            AWAY,
        ],
    ),
    sidebar("changes-managed", || picker(Repository::Managed), BRANCHES),
    sidebar("changes-local-only", || picker(Repository::LocalOnly), BRANCHES),
];

fn long_stack() -> TestHub {
    stack(159, 182)
}

#[expect(clippy::unwrap_used, reason = "the fixture always supplies a stack")]
fn stack(first: u64, checkout: u64) -> TestHub {
    let hub = TestHub::new();
    let id = workspace(&hub, &hub.project("roundhouse"), "origin/main", 3);
    let mut pull_request = protocol::fixtures::pull_request(checkout);
    let members = (first..=182).map(member).collect::<Vec<_>>();
    let stack = &mut pull_request.stack.as_mut().unwrap().said;
    stack.dependencies = members.iter().take_while(|pr| pr.number != pull_request.number).map(|pr| pr.number).collect();
    stack.members = Some(members);
    let pull_request = protocol::fixtures::checked(pull_request, 5, 0, if checkout == 182 { 2 } else { 0 });
    hub.set_pull_request(&id, Some(&OwnPullRequest { pull_request, local: Local::default() }));
    hub.on_worker_request(|request: &Compare| {
        // PR 179 adds every third file. Selecting the two preceding PRs brings in the rest.
        let range = &request.range;
        let files = match range.base.as_str() {
            "head-178" => files().skip(2).step_by(3).collect(),
            "head-176" => files().collect(),
            _ => return None,
        };
        let summary = ChangeSummary::new(range.base.clone().into(), files);
        Some(WorkerAnswer::Now(Ok(Compared { summary, tip: range.tip.clone() })))
    });
    let mut paths = worktree::FILES.iter().map(ToString::to_string).collect::<Vec<_>>();
    paths.extend(files().map(|file| file.path));
    paths.sort();
    paths.dedup();
    hub.set_worktree(WorktreeFiles { paths, folders: Vec::new(), truncated: false });
    hub
}

fn member(n: u64) -> StackMember {
    let pr = protocol::fixtures::pull_request(n);
    let said = pr.summary.said;
    let rollup = match n {
        179 | 166 => ChecksRollup::Failed,
        182 | 181 | 174 | 171 | 165 => ChecksRollup::Running,
        _ => ChecksRollup::Passed,
    };
    StackMember {
        state: Some(said.state),
        number: pr.number,
        title: if n == 176 { "List open pull requests".into() } else { said.about.title },
        url: said.about.url,
        head: said.head,
        base: format!("head-{}", n - 1).into(),
        rollup: Some(rollup),
    }
}

enum Repository {
    Managed,
    LocalOnly,
    Behind,
    Diverged,
}

#[expect(clippy::unwrap_used, reason = "the fixture uses a valid repository URL")]
fn picker(source: Repository) -> TestHub {
    let hub = TestHub::new();
    let project = hub.project("roundhouse");
    let base = if matches!(source, Repository::Managed) {
        hub.update_project(&project, |p| {
            p.origin = RepoOrigin::Remote {
                url: RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap(),
            };
        });
        "origin/main"
    } else {
        "main"
    };
    hub.workspace(&project, "checks-api");
    workspace(&hub, &project, base, FILES.len());
    hub.on_worker_request(move |_: &ReadBases| {
        let mut choices = BaseChoices {
            default: Some("origin/main".into()),
            branches: vec!["main".into(), "checks-api".into()],
            ..Default::default()
        };
        if matches!(source, Repository::LocalOnly) {
            choices.default = Some("main".into());
        } else {
            choices.local = Some(LocalBase {
                branch: "main".into(),
                head: "old".into(),
                upstream: "new".into(),
                ahead: u32::from(matches!(source, Repository::Diverged)),
                behind: 24,
                in_use: false,
            });
        }
        Some(WorkerAnswer::Now(Ok(choices)))
    });
    hub
}

fn branch(base: &str, count: usize) -> TestHub {
    let hub = TestHub::new();
    workspace(&hub, &hub.project("roundhouse"), base, count);
    hub
}

fn workspace(hub: &TestHub, project: &ProjectId, base: &str, count: usize) -> WorkspaceId {
    let id = hub.workspace(project, FOCUS);
    hub.update_workspace(&id, |ws| {
        ws.base_ref = Some(base.into());
        ws.branch = "checks-ui".into();
    });
    worlds::finished_chat(hub, &id);
    let value = ChangeSummary::new(patch::BASE_COMMIT.into(), files().take(count).collect());
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: id.clone(),
        changes: Observed::Current { value },
        rev: Rev::default(),
    });
    id
}

const FILES: &[(&str, u64, u64)] = &[
    ("apps/desktop/src/checks.rs", 53, 0),
    ("apps/desktop/src/sidebar.rs", 17, 6),
    ("apps/desktop/tests/ui/checks.rs", 32, 0),
    ("apps/desktop/tests/ui/sidebar.rs", 7, 2),
    ("crates/github/src/checks.rs", 45, 0),
    ("crates/github/src/pull_requests.rs", 12, 8),
    ("crates/github/tests/queries.rs", 18, 2),
    ("crates/hub/src/checks/mod.rs", 6, 0),
    ("crates/hub/src/checks/polling.rs", 64, 0),
    ("crates/hub/src/checks/reading.rs", 31, 0),
    ("crates/hub/src/hub.rs", 8, 3),
    ("crates/hub/src/pull_requests.rs", 24, 16),
    ("crates/hub/src/store.rs", 2, 1),
    ("crates/hub/tests/checks.rs", 72, 0),
    ("crates/hub/tests/pull_requests.rs", 17, 9),
    ("crates/protocol/src/checks.rs", 33, 0),
    ("crates/protocol/src/client.rs", 9, 5),
    ("crates/protocol/src/model.rs", 12, 2),
    ("crates/protocol/tests/checks.rs", 21, 0),
    ("crates/worker/src/git.rs", 7, 4),
    ("crates/worker/tests/git.rs", 6, 2),
    ("docs/guide/checks.md", 17, 0),
    ("docs/spec/sidebar.md", 8, 3),
];

fn files() -> impl Iterator<Item = ChangedFile> {
    FILES.iter().copied().map(|(path, added, removed)| ChangedFile {
        path: path.to_string(),
        from: None,
        status: if removed == 0 { ChangeStatus::Added } else { ChangeStatus::Modified },
        lines: Some(LineCounts { added, removed }),
        version: None,
        name_not_utf8: false,
    })
}
