use std::rc::Rc;

use client_ui::script::{shell_editor, shell_field};
use gpui_kit::assets::IconName;
use gpui_kit::base::input::EditorState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{
    App, Context, Div, Entity, InteractiveElement as _, ParentElement as _, Styled as _, Subscription,
    TestSupportExt as _, Window, div,
};
use look::{ButtonKind, ControlSize, Space, Type, Typeset as _};
use protocol::model::ProviderName;
pub use protocol::model::WorkspaceScripts as Commands;

use super::super::layout;
use super::ScriptContext;

struct Script {
    saved: String,
    editor: Entity<EditorState>,
    _edited: Subscription,
}

impl Script {
    fn new(saved: String, window: &mut Window, cx: &mut Context<ScriptDraft>) -> Self {
        let editor = shell_editor(saved.clone(), window, cx);
        let edited = cx.observe(&editor, |_, _, cx| cx.notify());
        Self { saved, editor, _edited: edited }
    }

    fn refresh(&mut self, latest: &str, window: &mut Window, cx: &mut App) {
        if latest == self.saved {
            return;
        }
        let value = self.editor.read(cx).value();
        if value.as_ref() == self.saved {
            self.reset(latest, window, cx);
        } else if value.as_ref() == latest {
            latest.clone_into(&mut self.saved);
        }
    }

    fn reset(&mut self, value: &str, window: &mut Window, cx: &mut App) {
        value.clone_into(&mut self.saved);
        self.editor.update(cx, |field, cx| field.set_value(value.to_owned(), window, cx));
    }

    fn field(&self, label: &'static str, hint: &'static str, window: &Window, cx: &App) -> Div {
        let changed = self.editor.read(cx).value().as_ref() != self.saved;
        v_flex()
            .gap(Space::Medium)
            .child(
                v_flex()
                    .gap(Space::Small)
                    .child(div().typeset(Type::Heading, window).child(label))
                    .child(div().text_color(look::colors(cx).text_muted).child(hint)),
            )
            .child(div().id(label).test_support().child(shell_field(&self.editor, changed, window, cx)))
    }
}

/// Keep one draft per project. Changing the preview never touches either editor.
pub struct ScriptDraft {
    setup: Script,
    archive: Script,
    pub expanded: bool,
    pub preview: Option<ProviderName>,
}

impl ScriptDraft {
    pub fn new(saved: Commands, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            setup: Script::new(saved.setup, window, cx),
            archive: Script::new(saved.archive, window, cx),
            expanded: false,
            preview: None,
        }
    }

    fn commands(&self, cx: &App) -> Commands {
        Commands {
            setup: self.setup.editor.read(cx).value().to_string(),
            archive: self.archive.editor.read(cx).value().to_string(),
        }
    }
}

pub type SaveScripts = Rc<dyn Fn(Commands, &mut App)>;

pub struct WorkspaceScripts<'a> {
    pub context: Option<ScriptContext<'a>>,
    pub draft: &'a Entity<ScriptDraft>,
    pub saved: &'a Commands,
    pub save: Option<SaveScripts>,
    pub error: Option<String>,
}

impl WorkspaceScripts<'_> {
    pub fn draw(self, window: &mut Window, cx: &mut App) -> Div {
        self.draft.update(cx, |draft, cx| {
            draft.setup.refresh(&self.saved.setup, window, cx);
            draft.archive.refresh(&self.saved.archive, window, cx);
        });
        let draft = self.draft.read(cx);
        let toggle = self.draft.clone();
        let button = look::button("show-variables", ButtonKind::Quiet, ControlSize::Regular, "Script variables")
            .icon(if draft.expanded { IconName::ChevronUp } else { IconName::ChevronDown })
            .on_click(move |_, _, cx| {
                toggle.update(cx, |draft, cx| {
                    draft.expanded = !draft.expanded;
                    cx.notify();
                });
            });
        let header = v_flex().gap(Space::Small).child(layout::header("Workspace scripts", button, window)).child(
            div()
                .text_color(look::colors(cx).text_muted)
                .child("These scripts run on every provider. Leave a field empty to use the repository’s script."),
        );
        let preview = self.draft.clone();
        let variables = self.context.as_ref().map(|context| {
            context.variables(
                draft.preview.as_ref(),
                move |id, cx| {
                    preview.update(cx, |draft, cx| {
                        draft.preview = Some(id);
                        cx.notify();
                    });
                },
                window,
                cx,
            )
        });
        let current = draft.commands(cx);
        let stale = draft.setup.saved != self.saved.setup || draft.archive.saved != self.saved.archive;
        layout::page(layout::FORM)
            .gap(Space::XLarge)
            .child(header)
            .children(variables)
            .children((current != *self.saved).then(|| self.actions(current, stale, window, cx)))
            .children(
                self.error.map(|error| look::banner(look::BannerKind::Error).id("script-save-error").child(error)),
            )
            .child(draft.setup.field("Setup script", "Runs after checkout in the workspace’s repository.", window, cx))
            .child(draft.archive.field("Archive script", "Runs before Roundhouse removes the worktree.", window, cx))
    }

    fn actions(&self, current: Commands, stale: bool, window: &Window, cx: &App) -> Div {
        let info = if stale { "Saved scripts changed. Discard to reload." } else { "Unsaved changes" };
        let (draft, saved, save) = (self.draft.clone(), self.saved.clone(), self.save.clone());
        let discard = look::button("discard", ButtonKind::Quiet, ControlSize::Regular, "Discard").on_click(
            move |_, window, cx| {
                draft.update(cx, |draft, cx| {
                    draft.setup.reset(&saved.setup, window, cx);
                    draft.archive.reset(&saved.archive, window, cx);
                    cx.notify();
                });
            },
        );
        let save = look::button("save", ButtonKind::Main, ControlSize::Regular, "Save scripts")
            .off(stale || save.is_none())
            .on_click(move |_, _, cx| {
                if let Some(save) = &save {
                    save(current.clone(), cx);
                }
            });
        h_flex()
            .gap(Space::Small)
            .child(div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(info))
            .child(div().flex_1())
            .child(discard)
            .child(save)
    }
}

#[cfg(test)]
mod tests {
    use client_core::records::HubRecords;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{AppContext as _, IntoElement, Render, TestAppContext};

    use super::*;

    struct Scripts {
        saved: Commands,
        draft: Entity<ScriptDraft>,
    }

    impl Render for Scripts {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let context = ScriptContext {
                providers: Ok(&HubRecords::default().snapshot().provider_configurations()),
                project_id: &"p".into(),
                project_name: "Web",
                hub_id: &"h".into(),
                hub_name: "Studio",
                preferred: None,
            };
            let this = cx.weak_entity();
            let save: SaveScripts = Rc::new(move |commands, cx| {
                this.update(cx, |view, cx| {
                    view.saved = commands;
                    cx.notify();
                })
                .unwrap();
            });
            WorkspaceScripts {
                context: self.draft.read(cx).expanded.then_some(context),
                draft: &self.draft,
                saved: &self.saved,
                save: Some(save),
                error: None,
            }
            .draw(window, cx)
        }
    }

    #[gpui_kit::test]
    fn changing_the_preview_keeps_edits_and_discard_loads_both_latest_scripts(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| look::apply(look::Combination::COMPUTER, cx));
        let (view, cx) = cx.add_window_view(|window, cx| {
            look::Combination::COMPUTER.give_to(window);
            let saved = Commands { setup: "make".into(), archive: "clean".into() };
            let draft = cx.new(|cx| ScriptDraft::new(saved.clone(), window, cx));
            Scripts { saved, draft }
        });
        let draft = cx.update(|_, cx| view.read(cx).draft.clone());
        cx.update(|window, cx| {
            let editor = draft.read(cx).setup.editor.clone();
            editor.update(cx, |editor, cx| editor.set_value("local edit", window, cx));
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.click("show-variables", cx));
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert!(draft.read(cx).expanded);
            assert_eq!(draft.read(cx).commands(cx).setup, "local edit");
            view.update(cx, |view, cx| {
                view.saved = Commands { setup: "remote edit".into(), archive: "new cleanup".into() };
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let current = draft.read(cx).commands(cx);
            assert_eq!(current.setup, "local edit");
            assert_eq!(current.archive, "new cleanup");
            window.click("discard", cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert_eq!(draft.read(cx).commands(cx).setup, "remote edit");
            assert!(window.find_all("save").is_empty());
        });
    }
}
