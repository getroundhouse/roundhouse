use std::time::Duration;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, ClipboardItem, Div, Entity, ParentElement as _, Pixels, Styled as _, Task, Window, px};
use look::{ButtonKind, ControlSize, Side, Space};
use protocol::model::{AwsRole, ProjectId, aws_trust};

use super::super::copyable::with_copy;
use super::super::rows::small;

/// As wide as the longest name.
const NAME: Pixels = px(104.0);

/// Opens and closes what's under it. `opened` is `None` until someone chooses.
pub(super) fn button(opened: &Entity<Option<bool>>, is_open: bool) -> Div {
    let opened = opened.clone();
    let button = look::button("aws-manual-setup", ButtonKind::Quiet, ControlSize::Regular, "Manual setup")
        .icon(if is_open { Lucide::ChevronUp } else { Lucide::ChevronDown })
        .stands_out(&[Side::Left])
        .on_click(move |_, _, cx| {
            opened.update(cx, |opened, cx| {
                *opened = Some(!is_open);
                cx.notify();
            });
        });
    h_flex().child(button)
}

/// What someone enters in AWS for it to trust this hub's agents in `project`.
pub(super) fn values(
    hostname: &str,
    project: &ProjectId,
    role: Option<&AwsRole>,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let steps = "Add the identity provider once for each AWS account. Then create a role with the trust policy, and \
                 enter its ARN above.";
    let steps = small(steps, window, cx);
    let url = format!("https://{}", aws_trust::provider(hostname));
    let url = with_copy("copy-provider", url, "Copy provider URL", window, cx);
    let audience = with_copy("copy-audience", aws_trust::AUDIENCE, "Copy audience", window, cx);
    let account = small("Replace ACCOUNT_ID with your AWS account’s ID.", window, cx).flex_1().min_w_0();
    let policy = aws_trust::policy(hostname, project, role);
    let policy = h_flex()
        .gap(Space::Medium)
        .child(copy_policy(project, policy.clone(), window, cx))
        .children(policy.contains(aws_trust::ACCOUNT_ID).then_some(account));
    v_flex()
        .gap(Space::Medium)
        .child(steps)
        .child(named("Provider URL", url, window, cx))
        .child(named("Audience", audience, window, cx))
        .child(named("Trust policy", policy, window, cx))
}

fn named(name: &'static str, held: Div, window: &Window, cx: &App) -> Div {
    let name = small(name, window, cx).w(NAME).flex_none();
    h_flex().gap(Space::Medium).child(name).child(held.flex_1().min_w_0())
}

/// How long the button says it copied, as the app's copy icons do.
const SAYS_COPIED_FOR: Duration = Duration::from_secs(2);

fn copy_policy(project: &ProjectId, policy: String, window: &mut Window, cx: &mut App) -> look::Button {
    let copied = window.use_keyed_state(format!("copied-policy-{project}"), cx, |_, _| None::<Task<()>>);
    let words = if copied.read(cx).is_some() { "Copied" } else { "Copy policy" };
    let button = look::button("copy-policy", ButtonKind::Outlined, ControlSize::Regular, words);
    button.on_click(move |_, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(policy.clone()));
        copied.update(cx, |copied, cx| {
            *copied = Some(cx.spawn(async move |copied, cx| {
                cx.background_executor().timer(SAYS_COPIED_FOR).await;
                let _ = copied.update(cx, |copied, cx| {
                    *copied = None;
                    cx.notify();
                });
            }));
            cx.notify();
        });
    })
}
