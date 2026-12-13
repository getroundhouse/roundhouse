use std::rc::Rc;

use client_ui::build_history::{Action, Actions, Build, Layout};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div};
use look::{ButtonKind, ControlSize, Lined as _, Space, Type, Typeset as _};
use protocol::client::machines::MachineChange;
use protocol::model::{ImageBuild, ImageState, InstanceId};

use super::Machine;

impl Machine {
    pub(super) fn history(&self, layout: Layout, window: &Window, cx: &App) -> Div {
        let mut builds = self.builds().peekable();
        if builds.peek().is_none() {
            return v_flex().child(look::nothing_to_show("No builds yet"));
        }
        let busy = self.busy(cx);
        let now = look::now_ms(cx);
        let machine = Rc::new(self.clone());
        let repos: Vec<_> = self.host.records.repositories(&self.host.project.id).collect();
        let mut rows = v_flex().children(layout.headings(window, cx));
        for build in builds {
            let image = build.id.clone();
            let log_open = self.log_open(&image, cx);
            let confirming =
                build.state == ImageState::Available && self.view.read(cx).confirm.as_ref() == Some(&image);
            let actions = Actions { state: build.state, busy, log_open, offline: self.host.hub.is_none() };
            let started = look::ago(build.started_at_ms, now);
            let label = format!("Build actions for {} · {started}", build.reason);
            let machine = machine.clone();
            let menu =
                actions.button(format!("build-actions-{image}"), label, move |action, window, cx| match action {
                    Action::ToggleLog => machine.toggle_log(&image, cx),
                    Action::RollBack => machine.view.update(cx, |view, cx| {
                        view.confirm = Some(image.clone());
                        cx.notify();
                    }),
                    Action::Delete => machine.ask_to_delete(&image, window, cx),
                });
            let revisions = repos
                .iter()
                .filter_map(|repo| build.commits.get(&repo.id).map(|commit| format!("{} {:.7}", repo.name, commit)))
                .collect();
            let removed = build.state == ImageState::Removed;
            let info = Build {
                reason: build.reason.clone(),
                started,
                revisions,
                state: build.state,
                duration: duration(build.started_at_ms, build.ended_at_ms),
                on_disk: build.allocated_bytes.filter(|_| !removed).map(storage),
            };
            let mut row = v_flex().line_under(cx).child(layout.row(info, menu, window, cx));
            if confirming {
                row = row.child(div().pb(Space::Large).child(self.rollback_confirmation(build, cx)));
            }
            if log_open {
                let mut log = v_flex().pb(Space::Large).gap(Space::Small);
                if removed && let Some(bytes) = build.allocated_bytes {
                    log = log.child(
                        div()
                            .typeset(Type::Detail, window)
                            .text_color(look::colors(cx).text_muted)
                            .child(format!("{} at build time", storage(bytes))),
                    );
                }
                row = row.child(log.child(self.output(build, window, cx)));
            }
            rows = rows.child(row);
        }
        rows
    }

    fn rollback_confirmation(&self, build: &ImageBuild, cx: &App) -> Div {
        let view = self.view.clone();
        let image = build.id.clone();
        let machine = self.clone();
        let actions = h_flex()
            .gap(Space::Small)
            .child(look::button("cancel", ButtonKind::Quiet, ControlSize::Regular, "Cancel").on_click(
                move |_, _, cx| {
                    view.update(cx, |v, cx| {
                        v.confirm = None;
                        cx.notify();
                    });
                },
            ))
            .child(
                look::button("confirm", ButtonKind::Main, ControlSize::Regular, "Use this image")
                    .off(self.busy(cx))
                    .on_click(move |_, _, cx| {
                        machine.change(MachineChange::RollBack { image: image.clone() }, cx);
                    }),
            );
        let question = "Use this image for new workspaces? Existing workspaces and the saved script stay as they are. The next successful build takes over.";
        v_flex().gap(Space::Medium).child(question).child(actions)
    }

    fn ask_to_delete(&self, id: &InstanceId, window: &mut Window, cx: &mut App) {
        let Some(build) = self.builds().find(|build| build.id == *id) else { return };
        let image = id.clone();
        let active = build.state == ImageState::Current;
        let effect = if !active {
            "You won’t be able to roll back to this image."
        } else if self.builds().any(|other| other.state == ImageState::Available) {
            "New workspaces will use the most recent remaining image."
        } else {
            "This is the last image. The next workspace will wait for a new one to build."
        };
        let title = if active { "Delete the current image?" } else { "Delete this image?" };
        let what = format!("{} on {}", self.host.project.name, self.name);
        let question = crate::asking::Question {
            id: "delete-image",
            title: title.into(),
            says: format!("This removes the image for {what}. {effect} Existing workspaces, the saved script and the build log stay as they are.").into(),
            keep: "Cancel",
            act: "Delete image",
            removes: true,
        };
        let machine = self.clone();
        crate::asking::ask(question, window, cx, move |_, cx| {
            machine.change(MachineChange::DeleteImage { image: image.clone() }, cx);
        });
    }
}

fn duration(start: i64, end: Option<i64>) -> Option<String> {
    let ms = end?.checked_sub(start)?;
    Some(match ms {
        ..0 => return None,
        0..1_000 => "<1s".into(),
        1_000..60_000 => format!("{}s", ms / 1_000),
        60_000..3_600_000 => format!("{}m {:02}s", ms / 60_000, ms / 1_000 % 60),
        _ => format!("{}h {:02}m", ms / 3_600_000, ms / 60_000 % 60),
    })
}

/// Allocation at build time. A provider may share some blocks with other images.
fn storage(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    let mib = bytes / MIB;
    if bytes == 0 {
        "0 B".into()
    } else if mib == 0 {
        "<1 MiB".into()
    } else if mib < 1024 {
        format!("{mib} MiB")
    } else {
        let tenths = (mib * 10 + 512) / 1024;
        format!("{}.{} GiB", tenths / 10, tenths % 10)
    }
}

#[cfg(test)]
mod tests {
    use super::duration;

    #[test]
    fn history_shows_elapsed_time_only_for_a_build_with_a_known_duration() {
        assert_eq!(duration(100, None), None);
        assert_eq!(duration(100, Some(99)), None);
        assert_eq!(duration(100, Some(100)).as_deref(), Some("<1s"));
        assert_eq!(duration(100, Some(59_999)).as_deref(), Some("59s"));
        assert_eq!(duration(100, Some(306_100)).as_deref(), Some("5m 06s"));
        assert_eq!(duration(100, Some(3_720_100)).as_deref(), Some("1h 02m"));
    }
}
