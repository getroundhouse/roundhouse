use std::rc::Rc;

use client_ui::use_command;
use gpui_kit::assets::IconName as Glyph;
use gpui_kit::{App, EntityId, IntoElement, ParentElement as _, RenderOnce, Window};
use look::{BannerKind, ButtonKind, ControlSize};
use protocol::client::HubStart;
use protocol::client::updates::{Channel as WireChannel, Check, HubUpdatesClient};
use update_feed::Channel;

use super::super::{Setting, rows};
use super::pages::{Releases, Status, channel, check_button, page};
use crate::app::Updating;

#[derive(IntoElement)]
pub(super) struct Page {
    pub(super) releases: Releases,
    pub(super) name: String,
    pub(super) settings: EntityId,
    pub(super) api: HubUpdatesClient,
    pub(super) automatic: Option<Rc<Setting>>,
}

impl RenderOnce for Page {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let selected = self.releases.channel();
        let check = use_command(format!("hub-update-check-{}", self.settings), window, cx);
        let save = use_command(format!("hub-update-channel-{}", self.settings), window, cx);
        let updating = self.updating();
        let status = if check.status(cx).is_waiting() {
            Status::checking()
        } else {
            let status = self.status(window, cx);
            if selected.is_some() && status.action.is_none() && !updating {
                let check = check.clone();
                let api = self.api.clone();
                status.with(check_button().on_click(move |_, _, cx| {
                    check.start("check for updates", api.check(), cx);
                }))
            } else {
                status
            }
        };
        let version = self.releases.hub_version.as_deref().unwrap_or_default();
        let mut content = page("Roundhouse Hub", version, &self.name, status, window, cx);
        let mut settings = gpui_kit::component::v_flex();
        if let Some(selected) = selected {
            let save = save.clone();
            let api = self.api;
            settings = settings.child(channel(
                selected,
                true,
                save.status(cx).is_waiting() || updating,
                move |selected, cx| {
                    let channel = match selected {
                        Channel::Stable => WireChannel::Stable,
                        Channel::Edge => WireChannel::Edge,
                    };
                    save.start("change the update channel", api.set_channel(channel), cx);
                },
                window,
                cx,
            ));
        }
        if let Some(error) = save.status(cx).failure() {
            settings = settings.child(look::banner(BannerKind::Error).id("hub-channel-error").child(error.to_owned()));
        }
        if let Some(automatic) = self.automatic {
            settings = settings.child(rows::row(&automatic, window, cx));
        }
        if let Some(error) = check.status(cx).failure() {
            content = content.child(look::banner(BannerKind::Error).id("hub-check-error").child(error.to_owned()));
        }
        content.child(settings)
    }
}

impl Page {
    fn updating(&self) -> bool {
        self.releases.service.as_ref().is_some_and(|s| matches!(s.offer, Some(Updating::Hub { updating: true, .. })))
    }

    fn status(&self, window: &mut Window, cx: &mut App) -> Status {
        let manual =
            || Status::info("Manual updates", format!("Install a newer version on {} to update this hub.", self.name));
        let Some(service) = &self.releases.service else {
            return if self.releases.hub_version.is_none() {
                Status::info("Waiting for the hub", "Reconnect to check for updates.")
            } else if self.releases.local_start == Some(HubStart::ByHand) {
                manual()
            } else {
                Status::info("Update status unavailable", "This hub hasn’t reported any updates.")
            };
        };
        if let Some(Updating::Hub { next, problem, updating, .. }) = &service.offer {
            if *updating {
                return Status::new(Glyph::Download, "Updating hub…", format!("Installing {next}."));
            }
            let update = self.releases.update.clone();
            let offered = if let Some(problem) = problem {
                Status::problem("Couldn’t update the hub", problem.clone())
            } else {
                Status::new(Glyph::Download, "Update available", format!("Version {next} is available."))
            };
            return offered.with(
                look::button("update-hub", ButtonKind::Main, ControlSize::Regular, "Update hub")
                    .on_click(move |_, _, cx| update(cx)),
            );
        }
        let status = &service.status;
        match &status.check {
            Check::NotManaged => manual(),
            Check::NotChecked if status.channel.is_some() => Status::checking(),
            Check::NotChecked => Status::info("No updates checked yet", "This hub checks for updates automatically."),
            Check::Failed { reason, .. } => Status::problem("Couldn’t check for updates", reason.clone()),
            Check::Checked(_) if status.channel == Some(WireChannel::Stable) && status.ahead == Some(true) => {
                Status::ahead()
            }
            Check::Checked(reading) => Status::current(reading.at_ms, window, cx),
        }
    }
}
