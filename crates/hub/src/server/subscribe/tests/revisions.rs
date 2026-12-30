use protocol::client::subscriptions::{Subject, Subscribe};
use protocol::client::{
    CLIENT_PROTOCOL_VERSION, ClientRequest, ClientResponse, HubFrame, HubNotice, Outcome, Reply, Request, comments,
    drafts,
};
use protocol::model::{DiffSide, GithubRepositoryName, IssueNumber, NewWorkspaceDraftToKeep, ReferenceAsk};

use super::given::{mark, ok, start};
use crate::hub::TerminalWorker;
use crate::hub::tests::terminal_in_w;
use crate::server::tests::Connection;

fn follows() -> Subscribe {
    let reference = ReferenceAsk {
        repository: GithubRepositoryName::named("example/project"),
        number: IssueNumber::try_from(7).unwrap(),
    };
    let subjects = [Subject::Hub, Subject::Terminal { id: "t".into() }, Subject::Reference { reference }];
    let starts = (1..).zip(subjects).map(|(id, subject)| start(id, subject));
    Subscribe { stop: Vec::new(), start: starts.collect() }
}

/// Every request but adding a comment, whose edit names it.
fn asked() -> Vec<ClientRequest> {
    let draft = NewWorkspaceDraftToKeep { text: "Next".into(), ..NewWorkspaceDraftToKeep::default() };
    vec![
        drafts::WorkspaceCommentDraft { id: "w".into(), draft: None }.into_request(),
        drafts::NewWorkspaceDraftKeep { draft }.into_request(),
        terminal_in_w("t2").into_request(),
    ]
}

#[tokio::test]
async fn only_the_hub_draft_goes_into_the_feed_from_these_replies_and_notices() {
    let dir = tempfile::tempdir().unwrap();
    let given = TerminalWorker::with_terminal(dir.path()).await;
    let mut client = Connection::greeted(&given.hub, CLIENT_PROTOCOL_VERSION).await;
    ok(&mut client, 1, follows()).await;
    let comment = comments::CommentAdd {
        workspace_id: "w".into(),
        path: "a.rs".into(),
        side: DiffSide::New,
        line: 1,
        range: None,
        text: "why".into(),
        client_request_id: None,
    };
    let ClientResponse::Comment(comment) = ok(&mut client, 2, comment).await else { panic!("not a comment") };
    let edit = comments::CommentEdit { id: comment.id, text: "why not".into() }.into_request();
    let mut replies = Vec::new();

    for (id, request) in (3..).zip(std::iter::once(edit).chain(asked())) {
        match client.reply(id, &request).await {
            Outcome::Response(reply) => replies.push(reply),
            Outcome::Error(error) => panic!("{request:?}: {error:?}"),
        }
    }
    given.worker.write_terminal_output(&"t".into(), b"$ ls").unwrap();
    mark(&given.hub, &mut client).await;
    client
        .until("the picture and both lists", |sent| {
            sent.iter().any(|frame| matches!(frame, HubFrame::TerminalPicture { .. }))
                && sent.iter().filter(|frame| matches!(frame, HubFrame::Listed { .. })).count() >= 2
        })
        .await;
    let [
        ClientResponse::Comment(comment),
        ClientResponse::Workspace(workspace),
        ClientResponse::NewWorkspaceDraft(draft),
        ClientResponse::Terminal(terminal),
    ] = replies.as_slice()
    else {
        panic!("{replies:?}")
    };
    let notices: Vec<_> = client
        .sent
        .iter()
        .filter_map(|frame| {
            let HubFrame::Notice { notice, .. } = frame else { return None };
            Some(notice)
        })
        .collect();
    let [HubNotice::NewWorkspaceDraft(changed), HubNotice::NewWorkspaceDraft(_)] = notices.as_slice() else {
        panic!("{notices:?}")
    };
    assert_eq!(changed, draft);
    assert!(comment.records().is_empty());
    assert!(workspace.records().is_empty());
    assert!(terminal.records().is_empty());
    assert_eq!(draft.records(), [protocol::model::Record::NewWorkspaceDraft(draft.clone())]);
    let listed = client.sent.iter().filter(|frame| matches!(frame, HubFrame::Listed { .. })).count();
    assert_eq!(listed, 2, "the hub and reference lists");
}
