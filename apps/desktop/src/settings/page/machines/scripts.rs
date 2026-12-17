use client_ui::script::{shell_editor, shell_field};
use gpui_kit::base::input::EditorState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Div, Entity, InteractiveElement as _, ParentElement as _, Styled as _, Subscription, TestSupportExt as _,
    Window, div,
};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::client::machines::MachineChange;
use protocol::model::MachineSettings;

use super::Machine;

#[derive(Clone)]
struct Fields {
    image: Entity<EditorState>,
}

pub(super) struct Drafts {
    original: MachineSettings,
    fields: Fields,
    _changes: Subscription,
}

impl Drafts {
    fn refresh(&mut self, saved: &MachineSettings, window: &mut Window, cx: &mut App) {
        let before = &mut self.original.image;
        let field = &self.fields.image;
        if *before != saved.image {
            let draft = field.read(cx).value();
            if draft.as_ref() == before {
                field.update(cx, |editor, cx| editor.set_value(saved.image.clone(), window, cx));
            } else if draft.as_ref() != saved.image {
                return;
            }
            before.clone_from(&saved.image);
        }
    }
}

impl Machine {
    pub(super) fn image_changed(&self, cx: &App) -> bool {
        self.view
            .read(cx)
            .drafts
            .as_ref()
            .is_some_and(|drafts| drafts.fields.image.read(cx).value().as_ref() != self.saved.image)
    }

    fn fields(&self, window: &mut Window, cx: &mut App) -> (Fields, MachineSettings) {
        let existing = self.view.update(cx, |view, cx| {
            let drafts = view.drafts.as_mut()?;
            drafts.refresh(&self.saved, window, cx);
            Some((drafts.fields.clone(), drafts.original.clone()))
        });
        if let Some(fields) = existing {
            return fields;
        }
        let fields = Fields { image: shell_editor(self.saved.image.clone(), window, cx) };
        self.view.update(cx, |view, cx| {
            let changes = cx.observe(&fields.image, |_, _, cx| cx.notify());
            view.drafts = Some(Drafts { original: self.saved.clone(), fields: fields.clone(), _changes: changes });
        });
        (fields, self.saved.clone())
    }

    pub(super) fn image_editor(&self, agent: Option<look::Button>, window: &mut Window, cx: &mut App) -> Div {
        let (fields, original) = self.fields(window, cx);
        let image = fields.image.read(cx).value().to_string();
        let folders = self
            .host
            .records
            .repositories(&self.host.project.id)
            .map(|r| format!("{}/", r.name))
            .collect::<Vec<_>>()
            .join(", ");
        let hint = format!("Runs once per build in the folder containing {folders}.");
        let changed = image != original.image;
        let body = field("Image script", agent, hint, &fields.image, changed, window, cx);
        let settings = MachineSettings { image, ..self.saved.clone() };
        body.children(changed.then(|| self.actions(settings, original.image != self.saved.image, window, cx)))
    }

    fn actions(&self, settings: MachineSettings, stale: bool, window: &Window, cx: &App) -> Div {
        let machine = self.clone();
        let view = self.view.clone();
        let saved = self.saved.clone();
        let label = if self.builds().next().is_none() { "Save and build" } else { "Save and rebuild" };
        let info = if stale { "Saved scripts changed. Discard to reload." } else { "Unsaved changes" };
        h_flex()
            .gap(Space::Small)
            .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(info))
            .child(div().flex_1())
            .child(look::button("discard", ButtonKind::Quiet, ControlSize::Regular, "Discard").on_click(
                move |_, window, cx| {
                    view.update(cx, |view, cx| {
                        if let Some(drafts) = &mut view.drafts {
                            drafts
                                .fields
                                .image
                                .update(cx, |field, cx| field.set_value(saved.image.clone(), window, cx));
                            drafts.original.image.clone_from(&saved.image);
                        }
                        view.writing = false;
                        cx.notify();
                    });
                },
            ))
            .child(
                look::button("save", ButtonKind::Main, ControlSize::Regular, label)
                    .off(stale || self.busy(cx))
                    .on_click(move |_, _, cx| machine.change(MachineChange::Save { settings: settings.clone() }, cx)),
            )
    }
}

fn field(
    label: &'static str,
    agent: Option<look::Button>,
    hint: String,
    editor: &Entity<EditorState>,
    changed: bool,
    window: &Window,
    cx: &App,
) -> Div {
    v_flex()
        .gap(Space::Medium)
        .child(
            v_flex()
                .gap(Space::Small)
                .child(
                    h_flex().justify_between().child(div().typeset(Type::Heading, window).child(label)).children(agent),
                )
                .child(div().text_color(look::colors(cx).text_muted).child(hint)),
        )
        .child(div().id(label).child(shell_field(editor, changed, window, cx)).test_support())
}
