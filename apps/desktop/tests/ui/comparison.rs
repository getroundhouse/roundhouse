use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::comparison::{BaseChoices, DiffRange, LocalBase};
use protocol::model::{ChecksRollup, GitDiff, Local, OwnPullRequest, PrState, StackMember, WorkspaceId};
use protocol::worker::{AdvanceBase, ReadBases};
use test_hub::{TestHub, WorkerAnswer};

use crate::support::{BASE_COMMIT, Diff, Ui, open_on_changes};

fn checkout(hub: &TestHub, id: &WorkspaceId) {
    let patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-before\n+after\n";
    hub.set_diff(id, GitDiff { base_commit: BASE_COMMIT.into(), patch: patch.into(), truncated: false });
}

fn stacked(hub: &TestHub, id: &WorkspaceId) {
    checkout(hub, id);
    hub.set_pull_request(id, Some(&stack(&[75, 12, 30])));
}

fn stack(numbers: &[u64]) -> OwnPullRequest {
    let mut pull_request = protocol::fixtures::pull_request(12);
    let members = numbers.iter().copied().map(|n| {
        let pr = protocol::fixtures::pull_request(n);
        let said = pr.summary.said;
        StackMember {
            state: Some(said.state),
            number: pr.number,
            title: said.about.title,
            url: said.about.url,
            head: said.head,
            base: format!("base-{n}").into(),
            rollup: None,
        }
    });
    pull_request.stack.as_mut().unwrap().said.members = Some(members.collect());
    OwnPullRequest { pull_request, local: Local::default() }
}

fn selected(ui: &Ui<'_>, diff: &Diff) -> Option<DiffRange> {
    ui.cx.read_entity(&diff.review, |r, _| r.comparison().cloned())
}

#[gpui_kit::test]
fn a_range_follows_stack_order_and_survives_all_files(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, id) = open_on_changes(cx, stacked);
    let branch = hub.workspace_record(&id).branch;
    ui.wait_for_editable_draft();
    ui.wait("the stack", |ui| ui.has("stack-30"));
    assert!(ui.bounds("stack-30").top() < ui.bounds("stack-12").top());
    assert!(ui.bounds("stack-12").top() < ui.bounds("stack-75").top());
    ui.click("stack-30");
    let one = DiffRange { base: "base-30".to_owned(), tip: Some("head-30".into()) };
    assert_eq!(selected(&ui, &diff), Some(one.clone()));
    ui.click("diff-base");
    ui.hover("stack-75");
    assert_eq!(selected(&ui, &diff), Some(one.clone()));
    ui.press("escape");
    assert!(!ui.has("base-cancel"));
    assert_eq!(selected(&ui, &diff), Some(one));
    ui.click("diff-base");
    ui.click("stack-75");
    let both = DiffRange { base: "head-75".to_owned(), tip: Some("head-30".into()) };
    assert_eq!(selected(&ui, &diff), Some(both.clone()));
    ui.wait("the range", |ui| ui.cx.read_entity(&diff.review, |r, _| r.tip_commit() == both.tip.as_ref()));
    ui.click("sidebar-tab-all-files");
    assert!(!ui.has("diff-base"));
    ui.click("sidebar-tab-changes");
    assert_eq!(selected(&ui, &diff), Some(both));
    ui.click("stack-checkout");
    assert_eq!(selected(&ui, &diff), None);
    assert_eq!(hub.workspace_record(&id).branch, branch);
}

#[gpui_kit::test]
fn a_closed_checkout_keeps_the_selected_pr_as_the_whole_stack_merges(cx: &mut TestAppContext) {
    let history = |states: [PrState; 3], base: &str| {
        let mut own = stack(&[75, 12, 30]);
        own.pull_request.summary.said.state = states[1];
        own.pull_request.summary.said.base = base.into();
        let stack = &mut own.pull_request.stack.as_mut().unwrap().said;
        let members = stack.members.as_mut().unwrap();
        members[1].base = base.into();
        for (member, state) in members.iter_mut().zip(states) {
            member.state = Some(state);
            member.rollup = Some(ChecksRollup::Failed);
        }
        own
    };
    let (hub, mut ui, diff, id) = open_on_changes(cx, |hub, id| {
        checkout(hub, id);
        let mixed = history([PrState::Merged, PrState::Closed, PrState::Open], "base-12");
        hub.set_pull_request(id, Some(&mixed));
    });
    ui.wait_for_editable_draft();
    ui.wait("the stack", |ui| ui.has("stack-30"));
    assert!(ui.bounds("stack-12").contains(&ui.bounds("stack-checkout").center()));
    ui.click("stack-30");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "base-30".into(), tip: Some("head-30".into()) }));
    ui.press("down");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "base-12".into(), tip: Some("head-12".into()) }));

    hub.set_pull_request(&id, Some(&history([PrState::Merged; 3], "squashed")));
    let merged = DiffRange { base: "squashed".into(), tip: Some("head-12".into()) };
    ui.wait("the selected PR’s new base", |ui| selected(ui, &diff).as_ref() == Some(&merged));
    ui.click("stack-75");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "base-75".into(), tip: Some("head-75".into()) }));
    ui.click("stack-30");
    ui.click("diff-base");
    ui.click("stack-12");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "head-12".into(), tip: Some("head-30".into()) }));
    ui.click("stack-checkout");
    assert_eq!(selected(&ui, &diff), None);
}

#[gpui_kit::test]
fn without_a_stack_a_new_base_keeps_workspace_edits(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, _) = open_on_changes(cx, checkout);
    ui.wait_for_editable_draft();
    hub.on_worker_request(|_: &ReadBases| {
        Some(WorkerAnswer::Now(Ok(BaseChoices {
            branches: vec!["next".into()],
            tags: vec!["next".into()],
            ..Default::default()
        })))
    });
    ui.click("diff-base");
    ui.click("find-base");
    ui.input("next");
    ui.wait("the tag", |ui| ui.has("base-Tag-next"));
    ui.click("base-Tag-next");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "refs/tags/next".into(), tip: None }));
    ui.click("diff-base");
    ui.click("base--Last commit");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "HEAD".into(), tip: None }));
    ui.click("diff-base");
    ui.click("base-Default-origin/main");
    assert_eq!(selected(&ui, &diff), None);
}

#[gpui_kit::test]
fn update_keeps_the_base_and_rereads_the_two_tips(cx: &mut TestAppContext) {
    let updated = Arc::new(AtomicBool::new(false));
    let read = updated.clone();
    let write = updated.clone();
    let (_hub, mut ui, diff, _) = open_on_changes(cx, |hub, id| {
        checkout(hub, id);
        hub.on_worker_request(move |_: &ReadBases| {
            let done = read.load(Ordering::SeqCst);
            Some(WorkerAnswer::Now(Ok(BaseChoices {
                default: Some("origin/main".into()),
                local: Some(LocalBase {
                    branch: "main".into(),
                    head: if done { "new" } else { "old" }.into(),
                    upstream: "new".into(),
                    ahead: 0,
                    behind: u32::from(!done),
                    in_use: false,
                }),
                ..Default::default()
            })))
        });
        hub.on_worker_request(move |asked: &AdvanceBase| {
            assert_eq!(asked.update.head.as_str(), "old");
            assert_eq!(asked.update.upstream.as_str(), "new");
            write.store(true, Ordering::SeqCst);
            Some(WorkerAnswer::Now(Ok(())))
        });
    });
    ui.click("diff-base");
    ui.wait("local main", |ui| ui.has("update-main"));
    ui.click("base-main");
    ui.click("diff-base");
    ui.wait("Update enabled", |ui| ui.on("update-main"));
    ui.click("update-main");
    ui.wait("the updated local base", |ui| updated.load(Ordering::SeqCst) && !ui.has("update-main"));
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "refs/heads/main".into(), tip: None }));
}

#[gpui_kit::test]
fn a_managed_clone_offers_workspace_branches_without_a_redundant_local_main(cx: &mut TestAppContext) {
    use protocol::model::{RepoOrigin, RepoUrl};
    use test_hub::Turn;
    let hub = TestHub::new();
    let project = hub.project("signals");
    hub.update_project(&project, |p| {
        p.origin =
            RepoOrigin::Remote { url: RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap() }
    });
    let other = hub.workspace(&project, "ledger");
    hub.update_workspace(&other, |ws| ws.branch = "main".into());
    let id = hub.workspace(&project, "points");
    hub.chat(&id, Turn::Idle, Vec::new());
    checkout(&hub, &id);
    hub.on_worker_request(|_: &ReadBases| {
        Some(WorkerAnswer::Now(Ok(BaseChoices {
            default: Some("origin/main".into()),
            branches: vec!["main".to_owned(), "ledger/payments".to_owned()],
            local: Some(LocalBase {
                branch: "main".into(),
                head: "old".into(),
                upstream: "new".into(),
                ahead: 0,
                behind: 1,
                in_use: false,
            }),
            ..Default::default()
        })))
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&id) && ui.pane().is_some());
    let diff = ui.open_changes();
    ui.click("diff-base");
    ui.wait("the other workspace branch", |ui| ui.has("base-Workspace-ledger/payments"));
    assert!(!ui.has("base-main"));
    assert!(!ui.has("base-Workspace-main"));
    assert!(!ui.has("update-main"));
    ui.click("base-Workspace-ledger/payments");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "refs/heads/ledger/payments".into(), tip: None }));
}

#[gpui_kit::test]
fn a_diverged_local_base_is_still_selectable(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, _) = open_on_changes(cx, checkout);
    hub.on_worker_request(|_: &ReadBases| {
        Some(WorkerAnswer::Now(Ok(BaseChoices {
            local: Some(LocalBase {
                branch: "main".into(),
                head: "old".into(),
                upstream: "new".into(),
                ahead: 1,
                behind: 4,
                in_use: false,
            }),
            ..Default::default()
        })))
    });
    ui.click("diff-base");
    ui.wait("the local branch", |ui| ui.has("update-main"));
    assert!(ui.off("update-main"));
    ui.click("base-main");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "refs/heads/main".into(), tip: None }));
}

#[gpui_kit::test]
fn the_arrow_keys_move_the_range_and_home_returns_to_the_checkout(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = open_on_changes(cx, stacked);
    ui.wait_for_editable_draft();
    ui.click("stack-30");
    ui.press("shift-down");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "head-75".into(), tip: Some("head-30".into()) }));
    ui.press("down");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "base-12".into(), tip: Some("head-12".into()) }));
    ui.press("home");
    assert_eq!(selected(&ui, &diff), None);
}

#[gpui_kit::test]
fn a_new_pr_below_the_tip_does_not_move_the_selection(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, id) = open_on_changes(cx, stacked);
    ui.click("stack-30");
    let original = selected(&ui, &diff);
    hub.set_pull_request(&id, Some(&stack(&[75, 12, 80, 30])));
    ui.wait("the new PR", |ui| ui.has("stack-80"));
    assert_eq!(selected(&ui, &diff), original);
    hub.set_pull_request(&id, Some(&stack(&[75, 12, 80])));
    ui.wait("the old tip to leave", |ui| !ui.has("stack-30"));
    assert_eq!(selected(&ui, &diff), None);
}

#[gpui_kit::test]
fn dragging_between_pull_requests_excludes_the_lower_one(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = open_on_changes(cx, stacked);
    let from = ui.bounds("stack-30").center();
    let to = ui.bounds("stack-75").center();
    ui.drag(from, to);
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "head-75".into(), tip: Some("head-30".into()) }));
}

#[gpui_kit::test]
fn a_large_pull_request_number_has_room_beside_its_status(cx: &mut TestAppContext) {
    let (hub, mut ui, _, id) = open_on_changes(cx, stacked);
    ui.wait("the stack", |ui| ui.has("stack-30"));
    let normal = ui.bounds("stack-30").size.width;
    hub.set_pull_request(&id, Some(&stack(&[75, 12, 123_456])));
    ui.wait("the longer number", |ui| ui.has("stack-123456"));
    assert!(ui.bounds("stack-123456").size.width > normal);
}

#[gpui_kit::test]
fn a_long_stack_draws_the_visible_rows_and_keeps_checkout_within_reach(cx: &mut TestAppContext) {
    let (_hub, mut ui, diff, _) = open_on_changes(cx, |hub, id| {
        checkout(hub, id);
        hub.set_pull_request(id, Some(&stack(&(1..=1000).collect::<Vec<_>>())));
    });
    ui.wait("pinned checkout", |ui| ui.has("stack-pin"));
    assert!(ui.has("stack-1000"));
    assert!(!ui.has("stack-500"));
    ui.click("stack-1000");
    assert!(selected(&ui, &diff).is_some());
    ui.click("stack-checkout");
    ui.wait("the checkout in the stack", |ui| ui.has("stack-12") && !ui.has("stack-pin"));
    assert!(!ui.has("stack-1000"));
    assert_eq!(selected(&ui, &diff), None);
    ui.scroll("stack-12", ScrollDelta::Pixels(point(px(0.0), px(40_000.0))));
    assert!(ui.visible("stack-1000"));
    assert!(ui.has("stack-pin"));
    ui.scroll("stack-999", ScrollDelta::Pixels(point(px(0.0), px(-40_000.0))));
    assert!(ui.visible("stack-origin/main"));
    assert!(ui.visible("stack-12"));
}

#[gpui_kit::test]
fn a_worker_without_comparisons_leaves_the_watched_changes_usable(cx: &mut TestAppContext) {
    use protocol::client::{ApiError, ErrorCode};
    use protocol::worker::Compare;
    let (hub, mut ui, diff, _) = open_on_changes(cx, stacked);
    hub.on_worker_request(|_: &Compare| {
        Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Unsupported, "unknown request"))))
    });
    ui.click("stack-30");
    ui.wait("the original changes", |ui| ui.has("file-a") && !ui.has("diff-base"));
    assert!(!ui.has("stack-30"));
    assert_eq!(selected(&ui, &diff), None);
    ui.click("file-a");
    ui.wait("the original patch", |ui| ui.cx.read_entity(&diff.review, |r, _| r.base_commit().is_some()));
}

#[gpui_kit::test]
fn an_older_workers_base_picker_closes_on_unsupported(cx: &mut TestAppContext) {
    use protocol::client::{ApiError, ErrorCode};
    let (hub, mut ui, _, _) = open_on_changes(cx, checkout);
    hub.on_worker_request(|_: &ReadBases| {
        Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Unsupported, "unknown request"))))
    });
    ui.click("diff-base");
    ui.wait("the picker to close", |ui| !ui.has("diff-base"));
    assert!(!ui.has("find-base"));
    assert!(ui.has("file-a"));
}

#[gpui_kit::test]
fn a_slow_lookup_skips_intermediate_edits_and_uses_the_latest_query(cx: &mut TestAppContext) {
    let (hub, mut ui, _, _) = open_on_changes(cx, checkout);
    let held = hub.hold_worker().of::<ReadBases>();
    ui.click("diff-base");
    ui.wait("initial lookup", |_| held.runs() == 1);
    ui.click("find-base");
    ui.input("ab");
    ui.input("cd");
    ui.input("ef");
    assert_eq!(hub.asked().count("Workspaces.bases"), 1);
    hub.on_worker_request(|query: &ReadBases| {
        Some(WorkerAnswer::Now(Ok(BaseChoices { tags: vec![query.query.clone()], ..Default::default() })))
    });
    held.release();
    ui.wait("the newest match", |ui| ui.has("base-Tag-abcdef"));
    assert_eq!(hub.asked().count("Workspaces.bases"), 2);
}

#[gpui_kit::test]
fn the_last_tag_is_reachable_in_a_long_list_of_matches(cx: &mut TestAppContext) {
    let (hub, mut ui, diff, _) = open_on_changes(cx, checkout);
    hub.on_worker_request(|_: &ReadBases| {
        let names = || (0..100).map(|i| format!("next-{i}")).collect();
        Some(WorkerAnswer::Now(Ok(BaseChoices {
            branches: names(),
            remotes: names(),
            tags: names(),
            ..Default::default()
        })))
    });
    ui.click("diff-base");
    ui.click("find-base");
    ui.wait("the first match", |ui| ui.visible("base-Local-next-0"));
    assert!(!ui.has("base-Tag-next-99"));
    ui.scroll("base-Local-next-1", ScrollDelta::Pixels(point(px(0.0), px(-15_000.0))));
    ui.wait("the last match", |ui| ui.visible("base-Tag-next-99"));
    ui.click("base-Tag-next-99");
    assert_eq!(selected(&ui, &diff), Some(DiffRange { base: "refs/tags/next-99".into(), tip: None }));
}
