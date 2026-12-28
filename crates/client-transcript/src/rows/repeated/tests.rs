use client_core::session_log::SessionLog;
use protocol::client::reader::{ItemId, Order};
use protocol::client::window::CallGroup;
use protocol::fixtures::events::text;
use protocol::model::{Place, Seq};

use super::CallGroups;
use crate::fixtures::{calls, event, log};
use crate::item_key::ItemKey;

fn at(place: u64) -> Order {
    Order { position: Place::new(place), id: ItemId { seq: Seq::new(place), member: 0 } }
}

fn group(first: u64, head: u64, last: u64, calls: u32) -> CallGroup {
    CallGroup { first: at(first).id, head: at(head), last: at(last), calls }
}

#[test]
fn a_call_is_in_the_group_the_hub_says_though_the_first_is_not_loaded() {
    let events = [(5, calls(&["d", "e"])), (6, calls(&["f"])), (7, text("note", "Done.")), (8, calls(&["g"]))];
    let log = log(events.map(|(seq, body)| event(Seq::new(seq), body))).with_groups(vec![group(2, 5, 6, 300)]);
    let groups = CallGroups::of(&log);

    let members: Vec<_> = log.items().iter().map(|item| groups.member(item)).collect();
    let [Some(head), Some(second), Some(last), None, None] = members.as_slice() else { panic!("three are in it") };
    assert!(head.is_head() && !second.is_head() && !last.is_head());
    assert!(!head.is_last() && !second.is_last() && last.is_last());
    for member in [head, second, last] {
        assert_eq!((member.key(), member.group.calls), (ItemKey::Event(Seq::new(2), 0), 300));
    }
}

#[test]
fn a_group_that_changes_is_measured_again_where_it_looks_different() {
    let redrawn = |before: Vec<CallGroup>, after: Vec<CallGroup>| {
        let mut groups = CallGroups::of(&SessionLog::default().with_groups(before));
        let mut redrawn = Vec::new();
        groups.update(&SessionLog::default().with_groups(after), |rows| redrawn.push((rows.start, rows.end)));
        redrawn
    };
    let whole = group(1, 1, 7, 7);

    assert!(redrawn(vec![whole], vec![whole]).is_empty());
    assert_eq!(redrawn(vec![whole], vec![group(1, 1, 9, 9)]), [(0, 1), (6, 9)], "it grew");
    assert_eq!(redrawn(vec![group(1, 5, 7, 7)], vec![group(1, 3, 7, 7)]), [(2, 5)], "more of it loaded");
    assert_eq!(
        redrawn(vec![whole], vec![group(1, 1, 3, 3), group(5, 5, 7, 3)]),
        [(0, 1), (2, 7), (4, 7)],
        "one failed"
    );
    assert_eq!(redrawn(vec![whole], vec![group(2, 2, 7, 6)]), [(0, 7), (1, 7)], "its first failed");
    assert_eq!(redrawn(vec![whole], vec![]), [(0, 7)]);
}
