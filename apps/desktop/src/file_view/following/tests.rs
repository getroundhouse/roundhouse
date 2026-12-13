use client_core::unsaved_edit::ReadIn;
use protocol::model::{CommitId, FileVersion};

use super::Following;
use crate::review::Held;

fn version(name: &str) -> FileVersion {
    FileVersion::from(name.to_string())
}

fn merging(name: &str) -> ReadIn {
    ReadIn { version: Some(version(name)) }
}

fn listed(name: &str) -> Held {
    Held::Changed(Some(version(name)))
}

fn unlisted(base: &str) -> Held {
    Held::Unlisted(CommitId::from(base))
}

/// A tab in front showing `shown`, from a read that's landed, with the summary at `held`.
fn showing(held: Option<Held>, shown: &str) -> Following {
    let mut following = Following::default();
    following.set_in_front(true, None);
    following.showing(held);
    assert!(following.ask(1));
    following.shows(Some(version(shown)));
    assert!(!following.landed(1, None));
    following
}

#[test]
fn a_summary_that_gives_what_shows_its_version_costs_no_read_and_one_that_gives_another_does() {
    let mut following = showing(Some(listed("1")), "1");

    assert!(!following.summary(Some(listed("1")), None), "as after a save from the app");
    assert!(following.summary(Some(listed("2")), None));
}

#[test]
fn the_first_summary_costs_no_read_where_it_lists_what_shows() {
    let mut following = showing(None, "1");

    assert!(!following.summary(Some(listed("1")), None));
    assert!(!following.refresh(None), "nor does a turn's end");
}

#[test]
fn without_a_version_of_what_shows_a_change_of_what_the_summary_says_is_there_reads() {
    let mut following = Following::default();
    following.set_in_front(true, None);
    following.showing(Some(listed("1")));
    assert!(following.ask(1));
    following.shows(None);
    assert!(!following.landed(1, None));

    assert!(!following.summary(Some(listed("1")), None), "as from a worker from before versions");
    assert!(following.summary(Some(listed("2")), None));
}

#[test]
fn a_file_the_summary_doesn_t_list_is_read_as_the_base_moves() {
    let mut following = showing(Some(unlisted("1111111")), "1");

    assert!(!following.summary(Some(unlisted("1111111")), None));
    assert!(following.summary(Some(unlisted("2222222")), None));
}

#[test]
fn a_file_whose_worker_couldn_t_read_it_is_read_on_each_summary() {
    let mut following = showing(Some(Held::Changed(None)), "1");

    assert!(following.summary(Some(Held::Changed(None)), None));
}

#[test]
fn a_summary_that_isn_t_known_says_nothing_and_vouches_for_nothing() {
    let mut following = showing(Some(listed("1")), "1");

    assert!(!following.summary(None, None));
    assert!(following.refresh(None), "so a turn's end reads it");
    assert!(following.ask(2));
    following.shows(Some(version("1")));
    assert!(!following.landed(2, None));
    assert!(!following.summary(Some(listed("1")), None), "and once known again, it's weighed as before");
}

#[test]
fn one_read_is_out_at_a_time_and_whatever_asks_meanwhile_reads_once_more_as_it_lands() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(following.ask(2));

    assert!(!following.ask(3), "as the edit asks");
    assert!(!following.ask(3), "twice");
    assert!(!following.landed(1, None), "an older read isn't the one out");
    assert!(following.landed(2, None));
    assert!(following.ask(3));
    assert!(!following.landed(3, None));
}

#[test]
fn a_summary_that_comes_while_a_read_is_out_is_weighed_as_it_lands() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(following.summary(Some(listed("2")), None));
    assert!(following.ask(2));

    assert!(!following.summary(Some(listed("3")), None), "while the read is out");
    following.shows(Some(version("2")));
    assert!(following.landed(2, None), "it found what the summary before said");
    assert!(following.ask(3));
    following.shows(Some(version("3")));
    assert!(!following.landed(3, None));
    assert!(!following.summary(Some(listed("3")), None));
}

#[test]
fn without_versions_a_summary_that_comes_while_a_read_is_out_reads_once_more_as_it_lands() {
    let mut following = Following::default();
    following.set_in_front(true, None);
    following.showing(Some(listed("1")));
    assert!(following.ask(1));

    assert!(!following.summary(Some(listed("2")), None));
    following.shows(None);
    assert!(following.landed(1, None));
    assert!(following.ask(2));
    assert!(!following.landed(2, None));
}

/// What's typed takes in the read's text once its merge lands, which is what then shows.
#[test]
fn a_read_being_merged_into_what_s_typed_is_weighed_by_what_it_found() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(following.summary(Some(listed("2")), None));
    assert!(following.ask(2));

    assert!(!following.landed(2, Some(&merging("2"))));
    assert!(following.ask(3));
    assert!(following.landed(3, Some(&merging("mid-write"))), "read once more");
}

/// A workspace comes back on screen. Its summary can arrive on either side of the read or its merge.
#[test]
fn a_summary_matching_the_returning_workspaces_read_costs_no_second_read() {
    let incoming = merging("2");
    for before_read in [false, true] {
        let mut following = showing(None, "1");
        assert!(following.refresh(None));
        assert!(following.ask(2));
        if before_read {
            assert!(!following.summary(Some(listed("2")), None));
        }
        assert!(!following.landed(2, Some(&incoming)));
        if !before_read {
            assert!(!following.summary(Some(listed("2")), Some(&incoming)));
        }
        assert!(!following.refresh(Some(&incoming)));
        assert!(!following.set_in_front(false, Some(&incoming)));
        assert!(!following.set_in_front(true, Some(&incoming)));
        following.shows(incoming.version.clone());
        assert!(!following.summary(Some(listed("2")), None));
    }
}

#[test]
fn a_pending_read_only_vouches_for_its_version_and_only_while_it_is_being_merged() {
    let incoming = merging("2");
    let mut following = showing(None, "1");
    assert!(following.ask(2));
    assert!(!following.landed(2, Some(&incoming)));

    assert!(following.summary(Some(listed("3")), Some(&incoming)), "a newer write");
    assert!(following.summary(Some(listed("1")), Some(&incoming)), "the file changed back");
    assert!(!following.summary(Some(listed("2")), Some(&incoming)));
    assert!(following.summary(Some(listed("2")), None), "the merge was dropped");
}

/// A read with no version, as through a link, says nothing of whether the file is as the summary says, so it reads no
/// more for the version of what showed before it.
#[test]
fn a_read_being_merged_with_no_version_isn_t_weighed_by_what_showed_before_it() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(following.summary(Some(listed("2")), None));
    assert!(following.ask(2));

    assert!(!following.landed(2, Some(&ReadIn { version: None })));
}

/// The read may have found the file in the middle of a write that ended as the summary says.
#[test]
fn a_read_that_finds_another_version_than_the_summary_s_is_read_once_more_for_each_summary() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(following.summary(Some(listed("2")), None));
    let mut read = 1;
    let mut reads_landing_on = |following: &mut Following, found: &str| {
        read += 1;
        assert!(following.ask(read));
        following.shows(Some(version(found)));
        following.landed(read, None)
    };

    assert!(reads_landing_on(&mut following, "mid-write"), "read once more");
    assert!(!reads_landing_on(&mut following, "mid-write"), "and only once");
    assert!(following.summary(Some(listed("3")), None), "until the next summary");
    assert!(reads_landing_on(&mut following, "mid-write"));
    assert!(!reads_landing_on(&mut following, "mid-write"));
}

#[test]
fn a_tab_that_isn_t_in_front_reads_for_nothing_but_its_edit_and_catches_up_as_it_comes_in_front() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(!following.set_in_front(true, None), "already in front");
    assert!(!following.set_in_front(false, None));

    assert!(!following.summary(Some(listed("2")), None));
    assert!(following.ask(2), "as the edit asks");
    assert!(!following.landed(2, None), "and nothing more, while behind");
    assert!(following.set_in_front(true, None));
    assert!(!following.set_in_front(true, None), "only as it comes in front");
}

#[test]
fn a_turn_s_end_reads_only_what_the_summary_doesn_t_vouch_for() {
    let mut listed_file = showing(Some(listed("1")), "1");
    let mut unlisted_file = showing(Some(unlisted("1111111")), "1");

    assert!(!listed_file.refresh(None));
    assert!(unlisted_file.refresh(None), "as one git ignores");
}

#[test]
fn a_turn_s_end_behind_the_tab_reads_once_it_comes_in_front() {
    let mut following = showing(Some(unlisted("1111111")), "1");
    following.set_in_front(false, None);

    assert!(!following.refresh(None));
    assert!(following.set_in_front(true, None));
    assert!(following.ask(2));
    assert!(!following.landed(2, None), "once");
}

#[test]
fn a_turn_s_end_while_a_read_is_out_reads_once_more_as_it_lands() {
    let mut following = showing(Some(unlisted("1111111")), "1");
    assert!(following.refresh(None));
    assert!(following.ask(2));

    assert!(!following.refresh(None));
    assert!(following.landed(2, None));
}

#[test]
fn another_file_shows_at_once_whatever_was_out_for_the_last() {
    let mut following = showing(Some(listed("1")), "1");
    assert!(following.ask(2));

    following.showing(Some(listed("9")));
    assert!(following.ask(3));
    assert!(!following.landed(2, None), "the last file's read");
    following.shows(Some(version("9")));
    assert!(!following.landed(3, None));
}
