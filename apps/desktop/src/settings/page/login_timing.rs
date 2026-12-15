//! Save the login first. Only offer to switch the running workspaces the hub found for that choice.
use client_core::Hub;
use gpui_kit::component::h_flex;
use gpui_kit::{App, Context, Div, ParentElement as _, Styled as _, Task, Window, div};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::client::github_accounts::GithubLoginPreview;
use protocol::model::WorkspaceId;

#[derive(Default)]
pub(super) struct Running {
    checking: Option<Task<()>>,
    offer: Option<(GithubLoginPreview, Vec<WorkspaceId>)>,
}

impl Running {
    pub(super) fn check<T: 'static>(
        &mut self,
        login: GithubLoginPreview,
        hub: &Hub,
        cx: &mut Context<T>,
        field: fn(&mut T) -> &mut Self,
    ) {
        self.offer = None;
        let reply = hub.ask(login.clone());
        self.checking = Some(cx.spawn(async move |this, cx| {
            let Ok(targets) = reply.recv().await else { return };
            if !targets.workspaces.is_empty() {
                let _ = this.update(cx, |page, cx| {
                    field(page).offer = Some((login, targets.workspaces));
                    cx.notify();
                });
            }
        }));
    }

    pub(super) fn action(
        &self,
        current: &GithubLoginPreview,
        disabled: bool,
        window: &Window,
        cx: &App,
        apply: impl Fn(Vec<WorkspaceId>, &mut App) + 'static,
    ) -> Option<Div> {
        let (login, workspaces) = self.offer.as_ref()?;
        if login != current {
            return None;
        }
        let ids = workspaces.clone();
        let (count, restart) = match ids.len() {
            1 => ("1 running workspace".to_owned(), "it restarts"),
            n => (format!("{n} running workspaces"), "they restart"),
        };
        let action = look::button("apply-github-now", ButtonKind::Borderless, ControlSize::Small, "Apply now")
            .accessibility_label(format!("Apply this login to {count} now"))
            .off(disabled)
            .on_click(move |_, _, cx| apply(ids.clone(), cx));
        Some(
            h_flex()
                .gap(Space::Small)
                .child(
                    div()
                        .min_w_0()
                        .typeset(Type::Detail, window)
                        .text_color(look::colors(cx).text_muted)
                        .child(format!("{count} will switch when {restart}.")),
                )
                .child(div().flex_none().child(action)),
        )
    }
}
