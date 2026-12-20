use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::listed::{Listed, ReferenceObservations};
use protocol::client::subscriptions::{Subject, Subscribe, Subscribed};
use protocol::client::{ApiError, ClientRequest, ClientResponse, ErrorCode, HubFrame, ReplyOutcome};
use protocol::model::{
    GithubRepositoryName, IssueNumber, Level, Observation, ObservationKey, Observed, ReferenceAsk, ReferenceSaid, Rev,
};

use super::super::held::{ChipKey, ChipsShown};
use crate::client::at_level::LevelSource;
use crate::client::follow::{Following, Source as _};
use crate::records::HubRecords;
use crate::stand_in_hub::{self, Does, refusing_every_start, starts, subscribed};
use crate::{RecordsFeed, SubscriptionItem};

const TIMEOUT: Duration = Duration::from_secs(10);

fn ask(n: u64) -> ReferenceAsk {
    ReferenceAsk { repository: GithubRepositoryName::named("o/r"), number: IssueNumber::try_from(n).unwrap() }
}

fn chips(numbers: &[u64]) -> Vec<ChipKey> {
    numbers.iter().map(|n| ChipKey::Github(ask(*n))).collect()
}

fn said(records: &RecordsFeed, ask: &ReferenceAsk) -> Observed<ReferenceSaid> {
    records.snapshot().reference_said(ask).clone()
}

#[derive(Clone, Default)]
struct Asked {
    followed: Arc<Mutex<BTreeMap<u64, Level>>>,
    subscribes: Arc<Mutex<Vec<Subscribe>>>,
}

impl Asked {
    fn follows(&self) -> Vec<Level> {
        let mut levels: Vec<Level> = self.followed.lock().values().cloned().collect();
        levels.sort_by_key(|level| format!("{level:?}"));
        levels
    }
}

fn hub_that_says_missing(socket: &std::path::Path) -> (crate::Connection, Asked) {
    let asked = Asked::default();
    let heard = asked.clone();
    let client = stand_in_hub::connect(socket, move |request| {
        if request == ClientRequest::AgentList {
            return Does::Answers(Box::new(ReplyOutcome::Error(agents_unknown())));
        }
        let ClientRequest::Subscribe(subscribe) = request else { return Does::Nothing };
        let mut followed = heard.followed.lock();
        for id in &subscribe.stop {
            followed.remove(id);
        }
        for start in &subscribe.start {
            followed.insert(start.subscription_id, start.subject.level());
        }
        heard.subscribes.lock().push(subscribe.clone());
        subscribed(&subscribe, |subscription_id, subject| {
            if *subject == Subject::Hub {
                return vec![HubFrame::Listed { subscription_id, listed: Listed::Hub(Box::default()) }];
            }
            let Subject::Reference { reference } = subject else { return Vec::new() };
            let said = Observed::Current { value: ReferenceSaid::Missing };
            let missing = Observation::Reference { reference: reference.clone(), said, rev: Rev::new(2) };
            let listed =
                ReferenceObservations { reference: reference.clone(), observations: vec![missing], rev: Rev::new(2) };
            vec![HubFrame::Listed { subscription_id, listed: Listed::Reference(listed) }]
        })
    });
    (client, asked)
}

/// A refusal to describe the hub's agents, which a client takes as none described.
fn agents_unknown() -> ApiError {
    ApiError::new(ErrorCode::Unsupported, "refused")
}

fn chip(n: u64) -> Level {
    Level::Reference { reference: ask(n) }
}

#[test]
fn what_views_show_is_followed_together_and_what_the_hub_sends_reaches_them() {
    let dir = tempfile::tempdir().unwrap();
    let (client, asked) = hub_that_says_missing(&dir.path().join("hub.sock"));
    let records = RecordsFeed::start(&client);
    waiting::thread::until(TIMEOUT, "the hub's records", || records.connected());
    let feed = records.chips();
    let (first, second) = (feed.view(), feed.view());
    while records.changed().try_recv().is_ok() {}

    first.show(chips(&[1, 2]));
    records.changed().recv_timeout(TIMEOUT).expect("the records' readers hear of what the chips' level sent");
    waiting::thread::until(TIMEOUT, "what the hub sent", || said(&records, &ask(2)) != Observed::NotKnown);
    let before_third = records.snapshot();
    second.show(chips(&[2, 3]));
    waiting::thread::until(TIMEOUT, "the third", || said(&records, &ask(3)) != Observed::NotKnown);
    assert_eq!(feed.unsaid(&before_third), ["o/r#3"]);
    assert!(feed.unsaid(&records.snapshot()).is_empty());
    let both = asked.follows();
    drop(first);
    waiting::thread::until(TIMEOUT, "the first view to go", || !asked.follows().contains(&chip(1)));
    // The copy lets go of it once the hub has answered, which is after the hub heard.
    waiting::thread::until(TIMEOUT, "what no view shows now to be let go of", || {
        said(&records, &ask(1)) == Observed::NotKnown
    });

    assert_eq!(both, [Level::Hub, chip(1), chip(2), chip(3)], "both views' together, each once");
    assert_eq!(asked.follows(), [Level::Hub, chip(2), chip(3)]);
    let last = asked.subscribes.lock().last().cloned().unwrap();
    assert_eq!((last.stop.len(), last.start.len()), (1, 0), "one request stops what's no longer shown: {last:?}");
    assert_eq!(said(&records, &ask(2)), Observed::Current { value: ReferenceSaid::Missing });
}

#[test]
fn past_the_most_chips_the_newest_views_are_kept() {
    let mut held = ChipsShown::default();
    held.add(1);
    held.add(2);
    let most = u64::try_from(protocol::client::github::MOST_REFERENCES_SHOWN).unwrap();
    held.show(1, chips(&(1..=most).collect::<Vec<_>>()));
    held.show(2, chips(&[most + 1]));

    let shown = held.shown();

    assert_eq!(shown.len(), protocol::client::github::MOST_REFERENCES_SHOWN);
    assert_eq!(shown.first(), Some(&ChipKey::Github(ask(most + 1))), "the newest view's");
    assert!(!shown.contains(&ChipKey::Github(ask(most))), "the oldest view's last");
}

#[test]
fn a_refused_start_is_asked_for_again_only_once_what_s_shown_changes() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let heard = stand_in_hub::listen(&socket, |request| {
        Does::Answers(Box::new(refusing_every_start(&request, ErrorCode::NotFound, "a stand-in has no issues")))
    });
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();
    let records = Following::unstarted(HubRecords::default());
    let (held, mut source) = (Mutex::new(ChipsShown::default()), LevelSource::<ChipKey>::new(records.reach()));
    held.lock().add(1);
    let _subscription = source.resume(&client, &held).unwrap();
    let mut show = |shown| {
        held.lock().show(1, shown);
        source.asked(Some(&client), &held, &|| {}).unwrap();
    };

    for _ in 0..3 {
        show(chips(&[1]));
    }
    let while_the_same = starts(&heard);
    show(chips(&[1, 2]));

    assert_eq!(while_the_same, [1], "asked for once, and refused");
    assert_eq!(starts(&heard), [2], "both, once what's shown changed");
}

#[test]
fn what_s_sent_of_a_chip_no_longer_followed_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (client, _) = hub_that_says_missing(&dir.path().join("hub.sock"));
    let records = Following::unstarted(HubRecords::default());
    let (held, mut source) = (Mutex::new(ChipsShown::default()), LevelSource::<ChipKey>::new(records.reach()));
    held.lock().add(1);
    held.lock().show(1, chips(&[1]));
    let _subscription = source.resume(&client, &held).unwrap();
    let listed = || {
        let said = Observed::Current { value: ReferenceSaid::Missing };
        let observation = Observation::Reference { reference: ask(1), said, rev: Rev::new(1) };
        let listed = ReferenceObservations { reference: ask(1), observations: vec![observation], rev: Rev::new(1) };
        SubscriptionItem::Listed(Box::new(Listed::Reference(listed)))
    };
    let held_of_it = || {
        let key = ObservationKey::Reference { reference: ask(1) };
        records.reach().read(|records| records.snapshot().observation(&key).is_some()).unwrap()
    };
    source.apply(&client, &held, listed()).unwrap();
    assert!(held_of_it(), "followed");

    held.lock().show(1, Vec::new());
    source.asked(Some(&client), &held, &|| {}).unwrap();
    source.apply(&client, &held, listed()).unwrap();

    assert!(!held_of_it(), "let go of, and not listed again by what came after");
}

#[test]
fn what_s_held_of_a_chip_stays_through_a_new_connection_until_its_level_lists_it() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub.sock");
    let _heard = stand_in_hub::listen(&socket, |_| {
        Does::Answers(Box::new(ReplyOutcome::Response(ClientResponse::Subscribed(Subscribed::default()))))
    });
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();
    let records = Following::unstarted(HubRecords::default());
    let (held, mut source) = (Mutex::new(ChipsShown::default()), LevelSource::<ChipKey>::new(records.reach()));
    held.lock().add(1);
    held.lock().show(1, chips(&[1]));
    let _first = source.resume(&client, &held).unwrap();
    let said = Observed::Current { value: ReferenceSaid::Missing };
    let observation = Observation::Reference { reference: ask(1), said, rev: Rev::new(1) };
    let listed = ReferenceObservations { reference: ask(1), observations: vec![observation], rev: Rev::new(1) };
    source.apply(&client, &held, SubscriptionItem::Listed(Box::new(Listed::Reference(listed)))).unwrap();

    source.reconnected();
    let _second = source.resume(&client, &held).unwrap();

    let key = ObservationKey::Reference { reference: ask(1) };
    assert!(records.reach().read(|records| records.snapshot().observation(&key).is_some()).unwrap());
}

#[test]
fn a_proposal_is_shared_until_the_last_view_leaves_and_keeps_the_latest_summary() {
    use protocol::client::listed::{ProposalListing, ProposalStanding, ProposalSummary};

    let dir = tempfile::tempdir().unwrap();
    let (client, _) = hub_that_says_missing(&dir.path().join("hub.sock"));
    let records = Following::unstarted(HubRecords::default());
    let (held, mut source) = (Mutex::new(ChipsShown::default()), LevelSource::<ChipKey>::new(records.reach()));
    let key = ChipKey::Proposal("p".into());
    for view in [1, 2] {
        held.lock().add(view);
        held.lock().show(view, vec![key.clone(), key.clone()]);
    }
    assert_eq!(held.lock().shown(), [key]);
    let _first = source.resume(&client, &held).unwrap();
    let listed = |rev, title: &str| {
        let summary =
            ProposalSummary { session_id: "s".into(), title: title.into(), standing: ProposalStanding::Waiting };
        let listed = ProposalListing { id: "p".into(), summary: Some(summary), rev: Rev::new(rev) };
        SubscriptionItem::Listed(Box::new(Listed::Proposal(listed)))
    };
    let snapshot = || records.reach().read(HubRecords::snapshot).unwrap();
    let title = || snapshot().proposal_listing(&"p".into()).and_then(|p| p.summary.as_ref()).map(|s| s.title.clone());
    let before = snapshot();
    source.apply(&client, &held, listed(4, "New title")).unwrap();
    assert!(snapshot().changes_since(&before).any());
    source.apply(&client, &held, listed(2, "Stale")).unwrap();
    held.lock().hide(1);
    source.asked(Some(&client), &held, &|| {}).unwrap();
    assert_eq!(title().as_deref(), Some("New title"));
    source.reconnected();
    let _second = source.resume(&client, &held).unwrap();
    assert_eq!(title().as_deref(), Some("New title"));
    source.apply(&client, &held, listed(5, "Revised")).unwrap();
    assert_eq!(title().as_deref(), Some("Revised"));
    held.lock().hide(2);
    source.asked(Some(&client), &held, &|| {}).unwrap();
    source.apply(&client, &held, listed(6, "Late")).unwrap();
    assert_eq!(title(), None);
}
