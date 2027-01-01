use std::collections::HashMap;

use desktop::app::HubSource;
use protocol::model::{ChecksRollup, Local, OwnPullRequest, StackMember};
use test_hub::{TestHub, Turn};

use super::{files, replies};

pub(super) const TOP: u8 = 182;
const START: &str = "long-stack";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Small,
    Branch,
    Short,
    Long,
    Middle,
    Far,
    Folder,
    Blocked,
    Offline,
}

impl Case {
    fn example(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Small => (
                "small-diff",
                "What changed in this workspace?",
                "Three files changed on a single branch. Open a file in **Changes**, or click **origin/main** above the files to change the comparison.",
            ),
            Self::Branch => (
                "branch-on-branch",
                "What does checks-ui add on top of checks-api?",
                "This workspace builds on `checks-api` without a pull request. Compare against `origin/main` to include both branches. The managed clone lists workspace branches and remote bases.",
            ),
            Self::Short => (
                "short-stack",
                "Can I see my edits separately from the pull request?",
                "The workspace is compared with `origin/main`, including local edits. Click **182** to see only that PR. Click **Checkout** to return to the workspace.",
            ),
            Self::Long => (
                START,
                "Which changes are included in this review?",
                "Click **179**, then click the base and choose **176** to review **177 through 179**. The base, **176**, is excluded. Your checkout stays at **182**.\n\nClick a number to review one PR. Click the base above the files, then point to a lower PR to preview a range and click to apply. You can also drag or Shift-click.\n\nSwitch to **All files** to see the checkout. **Changes** remembers your comparison. Click **Checkout** to return to your workspace edits.",
            ),
            Self::Middle => (
                "middle-checkout",
                "Which branch am I on?",
                "You have **178** checked out. Try selecting a range that includes it. Click **Checkout** for workspace edits, or **178** for just its committed changes. Switch to **All files** to see the checkout.",
            ),
            Self::Far => (
                "deep-checkout",
                "Where is my branch in this stack?",
                "The checkout is near the bottom, at **136**. Try scrolling just the stack, then click **Checkout** to jump back to your work.",
            ),
            Self::Folder => (
                "local-clone",
                "How does my local main compare with origin?",
                "This folder has its own local branches. Local `main` is 24 commits behind `origin/main`. Click **main** above the files. Try **Update** to simulate a fast-forward, or choose **origin/main** to change only the comparison.",
            ),
            Self::Blocked => (
                "local-blocked",
                "What if I can’t update main here?",
                "Local `main` and `origin/main` have diverged. Open the base picker. **Update** is disabled. You can still compare against `origin/main` without changing local `main`.",
            ),
            Self::Offline => (
                "local-only",
                "What can I compare without a remote?",
                "This folder has no remote. Click **main**, then **Branch, tag or commit…** to see local branches, and a tag. Search for `b73d20a` to choose a commit.",
            ),
        }
    }

    pub(super) fn checkout(self) -> u8 {
        match self {
            Self::Middle => 178,
            Self::Far => 136,
            _ => TOP,
        }
    }

    pub(super) fn first(self) -> Option<u8> {
        match self {
            Self::Short => Some(180),
            Self::Long | Self::Middle => Some(159),
            Self::Far => Some(135),
            _ => None,
        }
    }

    pub(super) fn root(self) -> &'static str {
        if self == Self::Offline { "main" } else { "origin/main" }
    }

    pub(super) fn default_base(self) -> &'static str {
        match self {
            Self::Branch => "checks-api",
            Self::Folder | Self::Blocked => "main",
            _ => self.root(),
        }
    }

    pub(super) fn branch(self) -> &'static str {
        match self {
            Self::Middle => "hub-checks",
            Self::Far => "account-access",
            _ => "checks-ui",
        }
    }
}

pub(crate) fn connect(hub: HubSource, args: &mut [String], cx: &mut gpui_kit::App) -> HubSource {
    if args.first().is_none_or(|arg| arg != "--stack-review") {
        return hub;
    }
    args[0] = START.into();
    let preview = TestHub::builder().clock(hub::Clock::system()).runs_no_browser().build();
    let project = preview.project("Changes");
    let mut cases = HashMap::new();
    for case in [
        Case::Small,
        Case::Branch,
        Case::Short,
        Case::Long,
        Case::Middle,
        Case::Far,
        Case::Folder,
        Case::Blocked,
        Case::Offline,
    ]
    .into_iter()
    .rev()
    {
        let (name, question, answer) = case.example();
        let id = preview.workspace(&project, name);
        preview.update_workspace(&id, |ws| {
            ws.branch = case.branch().into();
            ws.base_ref = Some(case.default_base().into());
        });
        preview.chat(&id, Turn::Idle, spec_screens::chats::answered(question, answer));
        let own = case.first().map(|first| request(case.checkout(), first));
        preview.set_pull_request(&id, own.as_ref());
        preview.set_diff(&id, files::diff(case, case.default_base(), None, false));
        cases.insert(format!("/workspaces/{name}"), case);
    }
    files::checkout(&preview);
    replies::install(&preview, cases);
    let source = hub.with_direct(preview.connector_with_seven());
    let mut keep = Some(preview);
    cx.on_app_quit(move |_| {
        drop(keep.take());
        async {}
    })
    .detach();
    source
}

fn request(n: u8, first: u8) -> OwnPullRequest {
    let mut pull_request = member(n);
    let stack = &mut pull_request.stack.as_mut().unwrap().said;
    stack.members = Some(
        (first..=TOP)
            .map(|i| {
                let pr = member(i);
                let said = pr.summary.said;
                StackMember {
                    state: Some(said.state),
                    number: pr.number,
                    title: said.about.title,
                    url: said.about.url,
                    head: said.head,
                    base: said.base,
                    rollup: said.rollup,
                }
            })
            .collect(),
    );
    OwnPullRequest { pull_request, local: Local::default() }
}

fn member(n: u8) -> protocol::model::PullRequest {
    let (failed, pending) = match n {
        179 | 166 => (2, 0),
        182 | 181 | 174 | 171 | 165 => (0, 2),
        _ => (0, 0),
    };
    let mut pull_request = protocol::fixtures::pull_request(n.into());
    pull_request.summary.said.about.title = title(n).into();
    pull_request.summary.said.rollup = Some(if failed > 0 {
        ChecksRollup::Failed
    } else if pending > 0 {
        ChecksRollup::Running
    } else {
        ChecksRollup::Passed
    });
    pull_request.summary.said.head = format!("{n:040x}").into();
    pull_request.summary.said.base = format!("{:040x}", n - 1).into();
    protocol::fixtures::checked(pull_request, 5, failed, pending)
}

pub(super) fn title(n: u8) -> &'static str {
    let names = [
        "Show checks in the sidebar",
        "Retry failed checks",
        "Link to the build log",
        "Report failures to the app",
        "Track checks in the hub",
        "Read check runs",
        "List open pull requests",
        "Refresh after a push",
        "Keep the last known status",
        "Watch branch changes",
        "Match upstream branches",
        "Read the default branch",
        "Handle renamed branches",
        "Detect missing repositories",
        "Follow repository moves",
        "Cache repository names",
        "Match remotes by URL",
        "Support SSH remotes",
        "Read Git configuration",
        "Report permission errors",
        "Read account permissions",
        "Handle expired logins",
        "Add the GitHub client",
        "Store account settings",
        "Cache account metadata",
        "Limit retries for failed reads",
        "Show the active account",
        "Restore the last account",
        "Remember repository ownership",
        "Check project permissions",
        "Read team memberships",
        "Report connection failures",
        "Retry a failed request",
        "Cancel requests on shutdown",
        "Refresh cached credentials",
        "Handle expired tokens",
        "Read system credentials",
        "Select a host by remote",
        "Support multiple hosts",
        "Resolve repository paths",
        "Use the selected remote",
        "Normalize host names",
        "Parse remote addresses",
        "Identify the account owner",
        "Store account preferences",
        "List local accounts",
        "Read account access",
        "Add account records",
    ];
    names[usize::from(TOP - n)]
}
