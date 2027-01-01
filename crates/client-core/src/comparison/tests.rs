use protocol::comparison::{BaseChoices, BaseMenu, DiffRange};
use protocol::model::StackMember;

use super::{Base, Highlight, Selection, references};

fn stack(numbers: &[u64]) -> Selection {
    let mut selection = Selection::workspace("topic".into(), Base::named("origin/main"));
    let members: Vec<_> = numbers
        .iter()
        .map(|&n| {
            let pr = protocol::fixtures::pull_request(n);
            let said = pr.summary.said;
            StackMember {
                number: pr.number,
                title: said.about.title,
                url: said.about.url,
                head: said.head,
                base: said.base,
                rollup: None,
                state: None,
            }
        })
        .collect();
    selection.with_stack(12.try_into().unwrap(), "origin/main", &members);
    selection
}

#[test]
fn the_same_endpoints_can_include_or_exclude_local_edits() {
    let mut selected = stack(&[75, 12, 30]);
    selected.span(2, 1);
    assert_eq!(selected.range(), Some(DiffRange { base: "head-75".into(), tip: None }));
    selected.span(2, 0);
    assert_eq!(selected.range(), None);
    selected.select(2);
    selected.span(2, 0);
    assert_eq!(selected.range(), Some(DiffRange { base: "base".into(), tip: Some("head-12".into()) }));
    assert_eq!(selected.highlight(2, None), Highlight::Outside);
    assert_eq!(selected.highlight(2, Some(0)), Highlight::Tip);
    assert_eq!(selected.highlight(1, Some(0)), Highlight::Included);
    assert_eq!(selected.highlight(1, Some(1)), Highlight::Outside);
}

#[test]
fn a_single_pr_follows_its_recorded_base_but_an_explicit_range_follows_the_chosen_heads() {
    let mut selected = stack(&[75, 12, 30]);
    selected.select(2);
    let one = DiffRange { base: "base".into(), tip: Some("head-12".into()) };
    assert_eq!(selected.range(), Some(one.clone()));
    selected.span(2, 2);
    assert_eq!(selected.range(), Some(one));

    selected.synchronize(stack(&[30, 12, 75]));
    assert_eq!(selected.range().unwrap().base, "base");
    assert!(selected.set_base(selected.at(1)));
    assert_eq!(selected.range().unwrap().base, "head-30");
    selected.select(2);
    selected.span(1, 2);
    assert_eq!(selected.range().unwrap().base, "head-30");
}

#[test]
fn both_prs_follow_a_reorder_until_the_base_is_above_its_tip() {
    let mut selected = stack(&[75, 12, 30]);
    selected.span(3, 1);
    let before = selected.range();
    assert!(selected.synchronize(stack(&[12, 75, 42, 30])));
    assert_eq!(selected.range(), before);
    assert_eq!(selected.base_position(), Some(2));
    assert_eq!(selected.tip(), 4);
    assert!(selected.synchronize(stack(&[12, 30, 75])));
    assert_eq!(selected.range(), None);
    assert_eq!(selected.tip(), 1);
}

#[test]
fn the_picker_qualifies_ambiguous_names_and_deduplicates_the_usual_bases() {
    let menu = BaseMenu {
        choices: BaseChoices {
            default: Some("origin/main".into()),
            branches: vec!["v1".into()],
            tags: vec!["v1".into()],
            ..Default::default()
        },
        workspaces: vec!["topic".into(), "other".into()],
    };
    let selected = stack(&[]);
    assert_eq!(
        selected.options(&menu),
        vec![(Base::named("origin/main"), "Default"), (Base::branch("other"), "Workspace")]
    );
    assert_eq!(&references(&menu)[2..], &[(Base::branch("v1"), "Local"), (Base::Ref("refs/tags/v1".into()), "Tag")]);
}
