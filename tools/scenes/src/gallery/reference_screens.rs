use gpui_kit::px;
use look::Region;
use protocol::model::{
    About, ChecksRollup, GithubRepositoryName, Issue, IssueNumber, IssueState, IssueSummary, PrState, ProposalId,
    PullRequest, PullRequestLink, PullRequestLinked, Read, Reference, ReferenceAsk, ReferenceLabel, Review,
    SessionStatus, Summary,
};
use spec_screens::chats;
use test_hub::{NOW_MS, TestHub};

use super::frame::{COMPOSER, FILE, Frame, PROPOSAL, Part};
use super::screens::FOCUS;
use super::steps::{Screen, Step, Target};
use super::worlds::chat_world;
use super::{proposal_chats, pull_requests, worktree};

const ASK: &str = "Where are we with the sidebar's pull request badges?";

/// One with its own link text and one in bold, which its chip doesn't take, and `#1999`, which GitHub has no issue for,
/// so its chip shows a broken link.
const REPLY: &str = "[#1158](https://github.com/example/roundhouse/pull/1158) is merged, so the hub reads every \
     workspace's pull request now, and [#1162](https://github.com/example/roundhouse/pull/1162) takes the sidebar's \
     last read of GitHub out of the client. Its checks are still running.\n\n\
     That leaves two edits waiting on your go-ahead:\n\n\
     - writing your decisions into [the badges' issue](https://github.com/example/roundhouse/issues/1021);\n\
     - **updating [#743](https://github.com/example/roundhouse/issues/743)**, which still records the old rule as \
     confirmed.\n\n\
     Once [#1021](https://github.com/example/roundhouse/issues/1021) has them, \
     [#1162](https://github.com/example/roundhouse/pull/1162) can say it closes it. The badge's colours follow \
     [example/signal-box#88](https://github.com/example/signal-box/issues/88), which is still open there, and \
     [#1999](https://github.com/example/roundhouse/issues/1999) must have been a typo.";

const DAY_MS: i64 = 24 * 60 * 60 * 1_000;

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn repository(name: &str) -> GithubRepositoryName {
    GithubRepositoryName::new("example", name).unwrap()
}

fn about(name: &str, kind_in_url: &str, number: u64, title: &str, days: i64) -> About {
    About {
        url: format!("https://github.com/example/{name}/{kind_in_url}/{number}"),
        title: title.to_string(),
        author: Some("ana-p".to_string()),
        opened_at_ms: NOW_MS - days * DAY_MS,
        comments: 0,
        labels: Vec::new(),
        body: String::new(),
    }
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn issue(name: &str, number: u64, title: &str, state: IssueState, days: i64) -> Reference {
    Reference::Issue(Issue {
        repository: repository(name),
        number: IssueNumber::try_from(number).unwrap(),
        summary: Read {
            said: IssueSummary { about: about(name, "issues", number, title, days), state },
            read_at_ms: NOW_MS,
        },
    })
}

/// Found by a chip, so with its summary alone.
fn pull(number: u64, title: &str, days: i64, change: impl FnOnce(&mut Summary)) -> Reference {
    let fixture = protocol::fixtures::pull_request(number);
    let mut said = fixture.summary.said;
    said.about = about("roundhouse", "pull", number, title, days);
    change(&mut said);
    Reference::PullRequest(PullRequest {
        repository: repository("roundhouse"),
        summary: Read { said, read_at_ms: NOW_MS },
        history: None,
        stack: None,
        checks: None,
        ..fixture
    })
}

fn saying(mut reference: Reference, change: impl FnOnce(&mut About)) -> Reference {
    match &mut reference {
        Reference::Issue(issue) => change(&mut issue.summary.said.about),
        Reference::PullRequest(pull_request) => change(&mut pull_request.summary.said.about),
        Reference::Unknown => {}
    }
    reference
}

fn references() -> Vec<Reference> {
    let label = |name: &str, color: &str| ReferenceLabel { name: name.to_string(), color: color.to_string() };
    let changes = |state, (added, removed), rollup, review| {
        move |said: &mut Summary| {
            (said.state, said.added, said.removed, said.rollup, said.review) =
                (state, added, removed, Some(rollup), review);
        }
    };
    let merged = changes(PrState::Merged, (412, 96), ChecksRollup::Passed, Review::Approved);
    let open = changes(PrState::Open, (188, 241), ChecksRollup::Running, Review::Required);
    vec![
        pull(1158, "Read every workspace's pull request in the hub", 6, merged),
        saying(pull(1162, "Take the sidebar's last read of GitHub out of the client", 1, open), |about| {
            about.comments = 2;
            about.body = "The sidebar asked GitHub for each workspace's pull request on its own. It now shows what \
                          the hub keeps, so every client agrees and GitHub is asked once."
                .to_string();
        }),
        saying(
            issue("roundhouse", 1021, "Decide how the sidebar's badges show a pull request", IssueState::Open, 12),
            |about| {
                about.comments = 6;
                about.labels =
                    vec![label("design", "d876e3"), label("sidebar", "0e8a16"), label("needs decision", "fbca04")];
                about.body = "A badge says where a workspace's pull request stands. Which states it shows, in what \
                          colours, and what a click on it does are still open."
                    .to_string();
            },
        ),
        issue("roundhouse", 743, "Record which pull request states the sidebar shows", IssueState::Done, 40),
        issue("signal-box", 88, "Name the badge colours", IssueState::Open, 3),
    ]
}

/// Links each repository to GitHub, so a chip names one in the chat's repository by its number alone.
fn on_github(hub: &TestHub) {
    for repo in hub.projects() {
        hub.link_to_github(&repo.id);
    }
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn links() -> TestHub {
    use spec_screens::{proposal_chats as proposals, question_chats};
    let hub = test_hub::TestHub::new();
    let focus = super::worlds::sidebar(&hub);
    let birch = hub.find_workspace("birch").unwrap();
    let other = hub.chat(&birch, SessionStatus::WaitingApproval, question_chats::question());
    hub.update_session(&other, |s| s.title = protocol::model::Title::tidied("Late arrivals"));
    let session = hub.session(&other).unwrap();
    for proposal in proposals::linked_proposals(&session) {
        hub.add_proposal(&proposal);
    }
    hub.update_workspace(&birch, |w| w.title = protocol::model::Title::tidied("Timetables"));
    hub.update_workspace(&focus, |w| w.title = protocol::model::Title::tidied("Train delays"));
    hub.chat(&focus, SessionStatus::Idle, proposals::linked(&session, hub.project("archive")));
    hub
}

fn file_link() -> TestHub {
    let prompt = "Where can I read about the file tab?";
    let reply = "See the [file guide](docs/guide/reference/the-diff.md:113) for how Markdown previews work.";
    chat_world(SessionStatus::Idle, chats::answered(prompt, reply))
}

fn linked_line() -> TestHub {
    let reply = format!("[Workspace]({}:22) holds the branch and worktree.", worktree::OPENED);
    let hub = chat_world(SessionStatus::Idle, chats::answered("Where is a workspace defined?", &reply));
    worktree::put_in(&hub);
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn named() -> TestHub {
    let hub = chat_world(SessionStatus::Idle, chats::answered(ASK, REPLY));
    on_github(&hub);
    for reference in references() {
        hub.add_reference(reference);
    }
    let typo = IssueNumber::try_from(1999).unwrap();
    hub.add_missing_reference(ReferenceAsk { repository: repository("roundhouse"), number: typo });
    let birch = hub.find_workspace("birch").unwrap();
    let url = "https://github.com/example/roundhouse/pull/1162".to_string();
    let mut pull_request = pull_requests::open();
    pull_request.pull_request.summary.said.about.url.clone_from(&url);
    // Which pull request it's on is what ties a chip to it, as the hub keeps it.
    let (repository, number) = (repository("roundhouse"), IssueNumber::try_from(1162).unwrap());
    let link = PullRequestLink { repository, number, url };
    hub.set_pull_request(&birch, Some(&pull_request));
    hub.update_workspace(&birch, |w| w.pull_request_link = Some(PullRequestLinked { link: Some(link) }));
    hub
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn proposal_naming() -> TestHub {
    let hub = proposal_chats::world();
    on_github(&hub);
    let mut proposal = hub.proposal(&ProposalId::from(spec_screens::proposal_chats::ID)).unwrap();
    proposal.current.proposed.context.push_str(
        " It's what [#1021](https://github.com/example/roundhouse/issues/1021) asks for, and \
         [#1162](https://github.com/example/roundhouse/pull/1162) has to merge first.",
    );
    hub.add_proposal(&proposal);
    for reference in references() {
        hub.add_reference(reference);
    }
    hub
}

const CHAT: Frame = Frame::Transcript(&[]);
const CARD: Frame = Frame::Transcript(&[Part::Region(Region::ReferenceCard)]);
const MENU: Frame = Frame::Transcript(&[Part::Menu]);
const CARD_AND_MENU: Frame = Frame::Transcript(&[Part::Region(Region::ReferenceCard), Part::Menu]);

pub(crate) const SCREENS: &[Screen] = &[
    Screen { name: "roundhouse-links", hub: Some(links), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "roundhouse-links-composer",
        hub: Some(links),
        frame: COMPOSER,
        steps: &[
            Step::Select(FOCUS),
            Step::WindowWidth(px(1320.0)),
            Step::Type(
                "In roundhouse://project/repo-1, compare roundhouse://workspace/ws-2 and roundhouse://chat/chat-6 with roundhouse://proposal/signals.",
            ),
        ],
    },
    Screen { name: "reply-file-chip", hub: Some(file_link), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "file-linked-line",
        hub: Some(linked_line),
        frame: FILE,
        steps: &[Step::Select(FOCUS), Step::FollowFile(worktree::OPENED), Step::WaitFor("file-lines"), Step::MoveAway],
    },
    Screen { name: "references", hub: Some(named), frame: CHAT, steps: &[Step::Select(FOCUS)] },
    Screen {
        name: "references-in-a-proposal",
        hub: Some(proposal_naming),
        frame: PROPOSAL,
        steps: &[Step::Select(FOCUS), Step::Click("open-proposal/8d0c6a5e-proposal"), Step::MoveAway],
    },
    Screen {
        name: "reference-card-issue",
        hub: Some(named),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("reference/#1021"), shows: Region::ReferenceCard.id() },
        ],
    },
    Screen {
        name: "reference-card-pull-request",
        hub: Some(named),
        frame: CARD,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("reference/#1162"), shows: Region::ReferenceCard.id() },
        ],
    },
    Screen {
        name: "reference-menu",
        hub: Some(named),
        frame: MENU,
        steps: &[Step::Select(FOCUS), Step::RightClick("reference/#1162")],
    },
    Screen {
        name: "reference-card-menu",
        hub: Some(named),
        frame: CARD_AND_MENU,
        steps: &[
            Step::Select(FOCUS),
            Step::Hover { on: Target::Id("reference/#1162"), shows: Region::ReferenceCard.id() },
            Step::Click("reference-more"),
        ],
    },
];
