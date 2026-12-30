use TaskKind::{Command, Monitor, Subagent, Wait};
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};

use super::*;

fn tasks(kinds: &[TaskKind]) -> Vec<Work> {
    kinds.iter().enumerate().filter_map(|(at, kind)| Work::task(&AgentTask::new(at.to_string(), *kind))).collect()
}

fn opened(groups: &[Group]) -> Folds {
    let mut folds = Folds::default();
    for group in groups {
        folds.choose(group.key(), Fold::Tasks, true);
    }
    folds
}

fn listed<'a>(work: &'a [Work], folds: &Folds) -> Vec<Line<&'a Work>> {
    work_lines(work.iter().map(|item| (item.group(), item)).collect(), |group| folds.is_open(&group.key(), Fold::Tasks))
}

const AGENTS: Group = Group::Tasks(TaskGroup::Subagents);
const COMMANDS: Group = Group::Tasks(TaskGroup::Commands);

#[test]
fn as_many_tasks_as_there_s_room_for_have_a_line_each_in_the_order_they_started() {
    let few = tasks(&[Command, Subagent, Monitor, Subagent]);
    assert_eq!(listed(&few, &opened(&[AGENTS])), few.iter().map(Line::One).collect::<Vec<_>>());
}

#[test]
fn more_are_listed_by_group_with_one_line_for_a_group_with_several() {
    let many = tasks(&[Command, Subagent, Monitor, Subagent, Command, Subagent]);
    for open in [false, true] {
        let folds = if open { opened(&[COMMANDS]) } else { Folds::default() };
        assert_eq!(
            listed(&many, &folds),
            [
                Line::Several { group: AGENTS, items: vec![&many[1], &many[3], &many[5]], open: false },
                Line::Several { group: COMMANDS, items: vec![&many[0], &many[4]], open },
                Line::One(&many[2]),
            ]
        );
    }
}

#[test]
fn a_wait_on_the_pull_request_has_no_line_and_takes_no_room() {
    let work = tasks(&[Command, Wait, Command, Command, Command]);
    assert_eq!(work.len(), 4);
    assert_eq!(listed(&work, &Folds::default()), work.iter().map(Line::One).collect::<Vec<_>>());
}

#[test]
fn a_group_whose_line_goes_and_comes_back_starts_closed() {
    let mut work = tasks(&[Subagent, Subagent, Command, Command]);
    work.push(Work::Follow(crate::transcript::FollowStatus {
        follow: protocol::fixtures::pull_request_wait("first").into(),
        read: None,
        destination: None,
    }));
    let mut folds = opened(&[AGENTS, COMMANDS, Group::Follows]);
    let is_open = |folds: &Folds, group: Group| folds.is_open(&group.key(), Fold::Tasks);
    forget_gone(&work, &mut folds);
    assert!(is_open(&folds, AGENTS) && is_open(&folds, COMMANDS), "both still have a line");
    assert!(!is_open(&folds, Group::Follows), "one follow has no header");
    forget_gone(&work[..4], &mut folds);
    forget_gone(&work, &mut folds);
    assert!(!is_open(&folds, AGENTS) && !is_open(&folds, COMMANDS));
}

proptest! {
    #![proptest_config(Config {
        rng_seed: RngSeed::Fixed(1),
        failure_persistence: None,
        ..Config::default()
    })]

    #[test]
    fn four_lines_cover_all_work_once_and_only_chosen_groups_open(
        groups in vec(proptest::sample::select(Group::ALL), 0..80),
        open in proptest::sample::subsequence(Group::ALL.to_vec(), 0..=Group::ALL.len()),
    ) {
        let work = groups.iter().copied().zip(0..).collect();
        let lines = work_lines(work, |group| open.contains(&group));
        prop_assert!(lines.len() <= 4);
        let mut reached = Vec::new();
        for line in lines {
            match line {
                Line::One(id) => reached.push(id),
                Line::Several { group, items, open: expanded } => {
                    prop_assert!(groups.len() > 4 && items.len() > 1);
                    prop_assert_eq!(expanded, open.contains(&group));
                    prop_assert!(items.windows(2).all(|pair| pair[0] < pair[1]));
                    prop_assert!(items.iter().all(|&id| groups[id] == group));
                    reached.extend(items);
                }
            }
        }
        reached.sort_unstable();
        prop_assert_eq!(reached, (0..groups.len()).collect::<Vec<_>>());
    }
}

#[test]
fn a_fifth_item_groups_tasks_and_follows_and_opening_one_leaves_the_other_closed() {
    let mut work = vec![(AGENTS, 1), (AGENTS, 2), (Group::Follows, 3), (Group::Follows, 4)];
    assert_eq!(work_lines(work.clone(), |_| false), [Line::One(1), Line::One(2), Line::One(3), Line::One(4)]);
    work.push((Group::Follows, 5));
    assert_eq!(
        work_lines(work, |group| group == Group::Follows),
        [
            Line::Several { group: AGENTS, items: vec![1, 2], open: false },
            Line::Several { group: Group::Follows, items: vec![3, 4, 5], open: true },
        ]
    );
}
