use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window};
use look::{ButtonKind, ControlSize, Lined as _, Space};
use protocol::model::ImageState;

use super::ProviderPage;
use crate::build_history::{Actions, Build, Layout};

fn confirm() -> Div {
    let actions = h_flex()
        .justify_end()
        .gap(Space::Small)
        .child(look::button("cancel", ButtonKind::Quiet, ControlSize::Regular, "Cancel"))
        .child(look::button("rollback", ButtonKind::Main, ControlSize::Regular, "Use this image"));
    v_flex().gap(Space::Medium).pb(Space::Large)
        .child("Use this image for new workspaces? Existing workspaces and the saved script stay as they are. The next successful build takes over.")
        .child(actions)
}

pub(super) fn page(page: ProviderPage, window: &Window, cx: &App) -> Div {
    use ImageState::{Available, Current, Failed, Removed};

    let (newer, older) = if page == ProviderPage::RolledBack { (Available, Current) } else { (Current, Available) };
    let layout = Layout::Columns;
    let mut rows = v_flex().children(layout.headings(window, cx));
    for (state, started, reason, revision, duration, size) in [
        (newer, "Just now", "Image script changed", "b3af257", "4m 38s", Some("4.8 GiB")),
        (Failed, "8 minutes ago", "Manual rebuild", "b3af257", "1m 12s", None),
        (older, "2 hours ago", "Image script added", "0bc4233", "5m 03s", Some("4.3 GiB")),
        (Removed, "3 hours ago", "First image", "0bc4233", "58s", None),
    ] {
        let build = Build {
            reason: reason.into(),
            started: started.into(),
            revisions: vec!["roundhouse 2e329d7".into(), format!("signals {revision}")],
            state,
            duration: Some(duration.into()),
            on_disk: size.map(str::to_owned),
        };
        let controls = Actions { state, log_open: false, busy: false, offline: false };
        let menu = controls.button(started, "Build actions".into(), |_, _, _| {});
        let confirming = state == Available && page == ProviderPage::ConfirmRollback;
        rows = rows.child(
            v_flex().line_under(cx).child(layout.row(build, menu, window, cx)).children(confirming.then(confirm)),
        );
    }
    rows
}
