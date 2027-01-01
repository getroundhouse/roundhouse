use std::sync::Arc;

use protocol::model::PrState;

use super::super::parse::Metadata;
use super::super::stacks::Stacks;
use super::reader::{ask, number, pull_request};
use super::*;
use crate::{Github, GithubConfig, GithubToken, Leaving, PullRequestState, PullRequests, Script, StandIn};

#[test]
fn a_partial_stack_can_still_tell_which_pull_requests_are_open_below_it() {
    let mut pr = pull_request(7);
    let metadata = Metadata::read(&pr).unwrap();
    pr["stack"]["entries"]["nodes"][1]["pullRequest"] = json!({"number":3,"state":"OPEN"});
    let id = "S1".into();
    let mut stacks = Stacks::default();
    stacks.take(&id, &pr);
    let stack = stacks.read(&id).unwrap().unwrap();

    assert_eq!(stack.dependencies(&metadata).unwrap(), [number(3)]);
    assert_eq!(metadata.destination, "main");
    stacks.take(&id, &pr);
    assert!(stacks.memberships().is_empty());
}

#[test]
fn duplicate_or_missing_entries_cannot_make_a_stack() {
    let mut pr = pull_request(7);
    let first = pr["stack"]["entries"]["nodes"][0].clone();
    for bad in [Value::Null, first, json!({"position":1,"pullRequest":{"number":8,"state":"OPEN"}})] {
        pr["stack"]["entries"]["nodes"][1] = bad;
        let id = "S1".into();
        let mut stacks = Stacks::default();
        stacks.take(&id, &pr);
        assert!(stacks.read(&id).is_err());
    }
}

async fn read_stack(pulls: PullRequests, asks: Vec<crate::PullRequestsAsk>) -> (crate::PullRequestsRead, Vec<String>) {
    let github = StandIn::with(Script { pull_requests: Some(pulls), ..Script::default() }).await;
    let calls = Github::new(GithubConfig::at(github.api()));
    let read = calls.read_pull_requests(&GithubToken::new("token"), asks, Leaving::ForOthers).await;
    (read, github.asked())
}

#[tokio::test]
async fn workspace_and_follow_share_one_stack_but_only_the_follow_requests_dependency_details() {
    let prs = PullRequests::default();
    prs.set(1, PullRequestState::Merged);
    prs.set(2, PullRequestState::Closed);
    prs.set(3, PullRequestState::Open);
    prs.set(7, PullRequestState::Open);
    prs.set(8, PullRequestState::Passed);
    prs.stack(&[1, 2, 3, 7, 8]);
    let workspace =
        crate::PullRequestsAsk::selected(protocol::model::GithubRepositoryName::named("example/project"), number(7));

    let (read, queries) = read_stack(prs, vec![workspace, ask("project", &[7])]).await;
    let [review, follow] = <[_; 2]>::try_from(read.answers).unwrap().map(Result::unwrap);
    assert_eq!(review.snapshot.pull_requests.len(), 1);
    let stack = review.with_stack(number(7)).unwrap().stack.unwrap().said;
    let members: Vec<_> = stack.members.unwrap().into_iter().map(|m| (m.number.get(), m.state.unwrap())).collect();
    assert_eq!(
        members,
        [(1, PrState::Merged), (2, PrState::Closed), (3, PrState::Open), (7, PrState::Open), (8, PrState::Open)]
    );
    assert_eq!(stack.dependencies, [number(3)]);
    assert_eq!(follow.snapshot.pull_requests.iter().map(|pr| pr.number.get()).collect::<Vec<_>>(), [3, 7]);
    assert!(follow.snapshot.pull_requests.iter().all(|pr| pr.stack_said().unwrap().members.is_none()));
    let shared = read.facets[0].facets.membership.as_ref().unwrap();
    assert!(read.facets.iter().all(|row| Arc::ptr_eq(shared, row.facets.membership.as_ref().unwrap())));
    let all = queries.join(" ");
    assert_eq!(all.matches("entries(first:").count(), 2, "one read and one confirmation");
    assert_eq!(all.matches("p3: pullRequest").count(), 1);
    assert!(!all.contains("p1: pullRequest") && !all.contains("p2: pullRequest") && !all.contains("p8: pullRequest"));
}

#[tokio::test]
async fn completed_pull_requests_keep_their_stack_without_requiring_branch_rules_or_lower_checks() {
    for state in [PullRequestState::Merged, PullRequestState::Closed] {
        let prs = PullRequests::default();
        prs.set(3, state);
        prs.set(7, state);
        prs.stack(&[3, 7]);

        let (read, queries) = read_stack(prs, vec![ask("project", &[7])]).await;
        let pulls = read.answers.into_iter().next().unwrap().unwrap();
        assert_eq!(pulls.snapshot.pull_requests.len(), 1);
        let stack = pulls.with_stack(number(7)).unwrap().stack.unwrap().said;
        assert!(stack.dependencies.is_empty());
        let members = stack.members.unwrap();
        assert_eq!(members.len(), 2);
        assert!(members.iter().all(|member| member.state == Some(pulls.snapshot.pull_requests[0].said().state)));
        assert!(queries.iter().all(|query| !query.contains("b0: ref") && !query.contains("p3: pullRequest")));
    }
}

#[tokio::test]
async fn a_stack_spanning_query_batches_has_one_membership_and_one_confirmation() {
    let prs = PullRequests::default();
    let numbers: Vec<_> = (1..=53).collect();
    for n in &numbers {
        prs.set(*n, PullRequestState::Open);
    }
    prs.stack(&numbers);

    let (read, queries) = read_stack(prs, vec![ask("project", &numbers)]).await;

    let pulls = read.answers.into_iter().next().unwrap().unwrap();
    assert_eq!(pulls.snapshot.pull_requests.len(), numbers.len());
    assert_eq!(pulls.snapshot.get(number(53)).unwrap().stack_said().unwrap().dependencies.len(), 52);
    let all = queries.join(" ");
    assert_eq!(all.matches("entries(first:").count(), 2);
    assert_eq!(all.matches("contexts(first:").count(), numbers.len());
}

#[test]
fn a_push_on_a_later_page_invalidates_the_shared_stack_even_if_the_target_didnt_move() {
    let id = "S1".into();
    let mut stacks = Stacks::default();
    let mut pr = pull_request(7);
    stacks.take(&id, &pr);
    let connection = &mut pr["stack"]["entries"];
    let mut last = connection["nodes"].as_array_mut().unwrap().remove(0);
    connection["pageInfo"] = json!({"hasNextPage": true, "endCursor": "last"});
    stacks.take(&id, &pr);
    last["pullRequest"]["baseRefOid"] = json!("changed");
    pr["stack"]["entries"]["nodes"] = json!([last]);
    pr["stack"]["entries"]["pageInfo"] = json!({"hasNextPage":false});
    stacks.take(&id, &pr);

    let Err(error) = stacks.read(&id) else { panic!("the recorded base changed") };
    assert_eq!(error.code, ErrorCode::Conflict);
}

#[tokio::test]
async fn closing_the_target_stops_expansion_even_with_an_open_pull_request_below_it() {
    let prs = PullRequests::default();
    prs.set(3, PullRequestState::Open);
    prs.set(7, PullRequestState::Closed);
    prs.stack(&[3, 7]);

    let (read, queries) = read_stack(prs, vec![ask("project", &[7])]).await;

    let pulls = read.answers.into_iter().next().unwrap().unwrap();
    let review = pulls.with_stack(number(7)).unwrap();
    assert_eq!(review.stack_said().unwrap().members.as_ref().unwrap().len(), 2);
    assert_eq!(pulls.snapshot.pull_requests.len(), 1);
    assert!(queries.iter().all(|q| !q.contains("p3: pullRequest") && !q.contains("compare(headRef:")));
}
