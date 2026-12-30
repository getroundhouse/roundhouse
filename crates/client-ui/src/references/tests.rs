use look::{ChipKind, GithubState, PullRequestState};
use protocol::model::{PrState, PullRequestSaid, QueueState, ReferenceSaid};

use super::card::said_of;
use super::chip::kind_and_state;

fn pull_request(state: PrState, is_draft: bool, queue: Option<QueueState>) -> ReferenceSaid {
    let mut pull_request = PullRequestSaid::of(&protocol::fixtures::pull_request(1021));
    let said = &mut pull_request.summary;
    (said.state, said.is_draft, said.queue) = (state, is_draft, queue);
    ReferenceSaid::PullRequest(pull_request)
}

#[test]
fn a_pull_request_in_the_merge_queue_is_drawn_queued_until_it_is_done() {
    let queued = Some(QueueState::AwaitingChecks);
    let cases = [
        ((PrState::Open, false, None), Some(PullRequestState::Open)),
        ((PrState::Open, true, None), Some(PullRequestState::Draft)),
        ((PrState::Open, false, queued), Some(PullRequestState::Queued)),
        ((PrState::Open, true, queued), Some(PullRequestState::Queued)),
        ((PrState::Merged, false, queued), Some(PullRequestState::Merged)),
        ((PrState::Closed, false, queued), Some(PullRequestState::Closed)),
        ((PrState::Unknown, false, queued), None),
    ];

    let drawn = cases.map(|((state, is_draft, queue), _)| kind_and_state(&pull_request(state, is_draft, queue)));

    let expected = cases.map(|(_, state)| state.map(|state| (ChipKind::PullRequest, GithubState::from(state))));
    assert_eq!(drawn, expected);
}

#[test]
fn a_cards_words_for_a_pull_request_in_the_merge_queue_are_the_bars() {
    let queued = GithubState::from(PullRequestState::Queued);
    let cases = [
        ((queued, Some(QueueState::AwaitingChecks)), "Running checks in the queue"),
        ((queued, Some(QueueState::Unmergeable)), "Failed in the merge queue"),
        ((queued, Some(QueueState::Mergeable)), "Queued to merge"),
        ((GithubState::from(PullRequestState::Open), None), "Open"),
    ];

    let said = cases.map(|((state, queue), _)| said_of(state, queue));

    assert_eq!(said, cases.map(|(_, word)| ("Pull request", word)));
}

#[test]
fn a_link_can_open_a_chat_outside_the_current_workspace_and_only_reports_a_confirmed_miss() {
    use client_core::records::HubRecords;
    use protocol::client::chat_references::Reference;
    use protocol::link::Link;
    use protocol::model::ChatId;

    use super::roundhouse::Resolved;
    use crate::Destination;

    let mut held = HubRecords::default();
    let id = ChatId::from("other");
    let link = Link::Chat(id.clone());
    assert_eq!(Resolved::read(&held.snapshot(), &link), None);
    let chat = protocol::fixtures::chat_reference("other");
    let destination = Destination::Chat(chat.workspace_id.clone(), id.clone());
    held.apply_chip_references([(id.clone(), Reference::Found(chat).into())].into());
    assert_eq!(Resolved::read(&held.snapshot(), &link).and_then(Resolved::destination), Some(destination));
    held.apply_chip_references([(id.clone(), Reference::Missing(id).into())].into());
    assert!(matches!(Resolved::read(&held.snapshot(), &link), Some(Resolved::Missing(_))));
}
