use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Task, Window, div};
use look::{ButtonKind, ControlSize, IconSizing as _, Lined as _, Space, Type, Typeset as _};
use protocol::client::machines::{MachineChange, ReadBuildLog};
use protocol::model::{ImageBuild, ImageState, InstanceId};

use super::Machine;

pub(super) fn state(state: ImageState) -> &'static str {
    match state {
        ImageState::Current => "In use",
        ImageState::Building => "Building",
        ImageState::Failed => "Build failed",
        ImageState::Available => "Available",
        ImageState::RemovalPending => "Removal pending",
        ImageState::Removed => "Removed",
        ImageState::Unknown => "Unknown",
    }
}

pub(super) struct OpenLog {
    image: InstanceId,
    text: Option<String>,
    pub(super) close_on_success: bool,
    _reading: Task<()>,
}

impl Machine {
    pub(super) fn image(&self, window: &mut Window, cx: &mut App) -> Div {
        let current = self.builds().find(|b| b.state == ImageState::Current);
        let latest = self.builds().next();
        let failed = latest.is_some_and(|b| b.state == ImageState::Failed);
        let top = self.build_status(latest, current, failed, window, cx);
        let mut body = v_flex().gap(Space::XLarge).child(top);
        let can_start = current.is_some() || !failed && self.saved.image.is_empty();
        let action = if failed {
            "Fix with an agent"
        } else if self.saved.image.is_empty() {
            "Set up with an agent"
        } else {
            "Edit with an agent"
        };
        if self.saved.image.is_empty() && !self.view.read(cx).writing {
            let view = self.view.clone();
            body = body.child(
                h_flex().gap(Space::Medium).children(can_start.then(|| self.agent(action, true, cx))).child(
                    look::button("write", ButtonKind::Outlined, ControlSize::Regular, "Write a script").on_click(
                        move |_, _, cx| {
                            view.update(cx, |view, cx| {
                                view.writing = true;
                                cx.notify();
                            });
                        },
                    ),
                ),
            );
        } else {
            let agent = (can_start && !self.image_changed(cx)).then(|| self.agent(action, false, cx));
            body = body.child(self.image_editor(agent, window, cx));
        }
        if let Some(build) = latest {
            let heading = h_flex()
                .justify_between()
                .child(div().typeset(Type::Heading, window).child("Build log"))
                .child(self.log_button(build, cx));
            body = body.child(
                v_flex()
                    .gap(Space::Medium)
                    .line_over(cx)
                    .pt(Space::Large)
                    .child(heading)
                    .child(self.output(build, window, cx)),
            );
        }
        body
    }

    fn build_status(
        &self,
        latest: Option<&ImageBuild>,
        current: Option<&ImageBuild>,
        failed: bool,
        window: &Window,
        cx: &App,
    ) -> Div {
        let running = latest.is_some_and(|b| b.state == ImageState::Building);
        let title = if running {
            "Building a new image"
        } else if failed {
            "Build failed"
        } else if current.is_some() {
            "Base image ready"
        } else {
            "Prepare a base image"
        };
        let colors = look::colors(cx);
        let status = if running {
            Some((Lucide::LoaderCircle, colors.text_muted))
        } else if failed {
            Some((Lucide::CircleAlert, colors.stopped))
        } else {
            current.map(|_| (Lucide::CircleCheck, colors.done))
        };
        let heading = h_flex()
            .gap(Space::Small)
            .children(status.map(|(mark, ink)| Icon::new(mark).sized(look::IconSize::Large, window).text_color(ink)))
            .child(div().typeset(Type::Heading, window).child(title));
        let description = if let Some(current) = current {
            format!("New workspaces use the image built {}.", look::ago(current.started_at_ms, look::now_ms(cx)))
        } else if failed {
            "Check the build log and retry. A workspace on this provider needs a working image.".into()
        } else if running {
            "New workspaces will wait for this first image.".into()
        } else {
            "Roundhouse prepares every repository. Add a script to install tools and build the project once for new workspaces.".into()
        };
        let rebuild = if failed {
            "Retry build"
        } else if current.is_some() {
            "Rebuild"
        } else {
            "Build image"
        };
        let machine = self.clone();
        h_flex()
            .w_full()
            .gap(Space::Large)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(Space::Small)
                    .child(heading)
                    .child(div().text_color(look::colors(cx).text_muted).child(description)),
            )
            .children((!running).then(|| {
                look::button("rebuild", ButtonKind::Outlined, ControlSize::Regular, rebuild)
                    .off(self.busy(cx) || self.image_changed(cx))
                    .on_click(move |_, _, cx| machine.change(MachineChange::Rebuild, cx))
            }))
    }

    pub(super) fn log_open(&self, image: &InstanceId, cx: &App) -> bool {
        self.view.read(cx).log.as_ref().is_some_and(|log| log.image == *image)
    }

    pub(super) fn output(&self, build: &ImageBuild, window: &Window, cx: &App) -> Div {
        let full = self.view.read(cx).log.as_ref().filter(|log| log.image == build.id).and_then(|log| log.text.clone());
        let text = full.unwrap_or_else(|| {
            let lines = build.output.lines().rev().take(7).collect::<Vec<_>>();
            let mut text = lines.into_iter().rev().collect::<Vec<_>>().join("\n");
            if let Some(error) = &build.error {
                text.push('\n');
                text.push_str(error);
            }
            text
        });
        let output = if text.trim().is_empty() {
            match build.state {
                ImageState::Building => "Preparing repositories…",
                ImageState::Failed => "Build interrupted.",
                _ => "No script output recorded.",
            }
            .to_string()
        } else {
            text
        };
        div()
            .w_full()
            .line_left(cx)
            .pl(Space::Large)
            .typeset_code(window, cx)
            .text_color(look::colors(cx).text_muted)
            .child(output)
    }

    fn log_button(&self, build: &ImageBuild, cx: &App) -> look::Button {
        let id = build.id.clone();
        let machine = self.clone();
        let label = if self.log_open(&id, cx) { "Close log" } else { "View build log" };
        look::button(format!("log-{id}"), ButtonKind::Quiet, ControlSize::Small, label)
            .off(self.host.hub.is_none())
            .on_click(move |_, _, cx| machine.toggle_log(&id, cx))
    }

    pub(super) fn toggle_log(&self, id: &InstanceId, cx: &mut App) {
        let Some(hub) = &self.host.hub else { return };
        self.view.update(cx, |view, cx| {
            cx.notify();
            if view.log.take().is_some_and(|log| log.image == *id) {
                return;
            }
            let answer = hub.ask(ReadBuildLog { project: self.host.project.id.clone(), image: id.clone() });
            let image = id.clone();
            let reading = cx.spawn(async move |this, cx| {
                let result = answer.recv().await;
                let _ = this.update(cx, |view, cx| {
                    let Some(log) = view.log.as_mut().filter(|log| log.image == image) else { return };
                    match result {
                        Ok(read) => log.text = Some(read.text),
                        Err(error) => {
                            view.log = None;
                            view.error = Some(error.to_string());
                        }
                    }
                    cx.notify();
                });
            });
            view.log = Some(OpenLog { image: id.clone(), text: None, close_on_success: false, _reading: reading });
        });
    }

    fn agent(&self, label: &'static str, main: bool, cx: &App) -> look::Button {
        let host = self.host.clone();
        let provider = self.name.clone();
        let view = self.view.clone();
        let kind = if main { ButtonKind::Main } else { ButtonKind::Quiet };
        look::button("image-agent", kind, ControlSize::Regular, label).off(self.busy(cx)).on_click(
            move |_, window, cx| {
                let Some(hub) = &host.hub else { return };
                let asked = protocol::client::machines::StartImageSetup {
                    provider: provider.clone(),
                    project: host.project.id.clone(),
                    client_request_id: client_core::new_request_id(),
                };
                let answer = hub.ask(asked);
                let opened = host.opened.clone();
                view.update(cx, |view, cx| {
                    view.busy = true;
                    view.error = None;
                    cx.notify();
                    cx.spawn_in(window, async move |this, cx| {
                        let result = answer.recv().await;
                        let _ = this.update_in(cx, |view, window, cx| {
                            view.busy = false;
                            match result {
                                Ok(made) => opened(made, window, cx),
                                Err(error) => view.error = Some(error.to_string()),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                });
            },
        )
    }
}
