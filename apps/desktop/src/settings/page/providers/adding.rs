use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::{Anchor, App, AppContext as _, Entity, ParentElement as _, Styled as _, Window};
use look::{ButtonKind, ControlSize, Space};
use protocol::client::machines::{ChangeProvider, ProviderChange};
use protocol::model::{ProjectId, ProviderSettings};

use super::management::Editor;
use super::provider_rows;

impl Editor {
    pub(super) fn add(&self, window: &mut Window, cx: &mut App) {
        let name = cx.new(|cx| InputState::new(window, cx).default_value("Microsandbox"));
        let focus = name.clone();
        let scope = cx.new(|_| None::<ProjectId>);
        let editor = self.clone();
        look::open_dialog(window, cx, move |window, cx| {
            let access = scope.read(cx).clone();
            let label = name.read(cx).value().trim().to_owned();
            let valid = !label.is_empty() && label.len() <= 100;
            let fields = editor.add_fields(&name, &scope, window, cx);
            let editor = editor.clone();
            look::dialog("Add provider")
                .lead("Microsandbox runs each workspace in a Linux virtual machine on this hub.")
                .child(fields)
                .closes(look::button("cancel-add-provider", ButtonKind::Quiet, ControlSize::Large, "Cancel"))
                .confirms(
                    look::button("confirm-add-provider", ButtonKind::Main, ControlSize::Large, "Add provider")
                        .off(!valid),
                )
                .on_confirm(move |_, cx| {
                    if valid {
                        let settings = ProviderSettings { project: access.clone(), ..Default::default() };
                        editor.send(
                            ChangeProvider {
                                name: label.clone().into(),
                                expected: None,
                                change: ProviderChange::AddMicrosandbox { settings },
                            },
                            cx,
                        );
                    }
                    valid
                })
        });
        focus.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
    }

    fn add_fields(
        &self,
        name: &Entity<InputState>,
        scope: &Entity<Option<ProjectId>>,
        window: &Window,
        cx: &App,
    ) -> gpui_kit::Div {
        let (pick, choices) = (scope.clone(), self.clone());
        let button = provider_rows::select("new-access", self.access_label(scope.read(cx).as_ref())).menu(
            Anchor::TopRight,
            move |menu, _, cx| {
                let pick = pick.clone();
                let current = pick.read(cx).clone();
                choices.access_menu(menu, current.as_ref(), move |project, cx| {
                    pick.update(cx, |s, cx| {
                        *s = project;
                        cx.notify();
                    });
                })
            },
        );
        v_flex()
            .gap(Space::Small)
            .child("Name")
            .child(
                look::field("new-provider-name", name, look::FieldKind::Boxed, ControlSize::Regular)
                    .accessibility_label("Name"),
            )
            .child(provider_rows::setting("Available to", "", button, window, cx))
    }
}
