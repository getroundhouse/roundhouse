//! A chat's plan mode is the hub's, and the dialog's stays in the dialog until the workspace is made, so each place
//! says whether it's on and handles [`TogglePlanMode`] itself.

use std::path::PathBuf;

use client_ui::model_selection::{Choices, ChooseModel, Decision, Pick, Picker, Target};
use client_ui::references::Links;
use client_ui::{Composer, MessageEditor, PromptLayout, plan_mode};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable as _, InteractiveElement,
    IntoElement, ParentElement, Pixels, Styled, Window,
};
use look::Shaped as _;
use protocol::model::AttachmentId;

use crate::{TogglePlanMode, attached};

/// The composer's key context, where Shift-Tab turns plan mode on or off in place of the text field's own outdent.
pub(crate) const KEY_CONTEXT: &str = "Composer";
const PLUS_LABEL: &str = "Attachments and plan mode";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// There's no chat to change, as while a workspace's first is being made.
    Unavailable,
    Off,
    On,
}

impl Plan {
    pub(crate) fn of(planning: bool) -> Plan {
        if planning { Plan::On } else { Plan::Off }
    }
}

/// Desktop support for new prompts. Editing a queued prompt uses the same layout without
/// the drop target, model picker or plan mode shortcuts.
pub(crate) struct NewPrompt<'a, V> {
    pub layout: PromptLayout,
    pub readonly: bool,
    pub field: &'a MessageEditor,
    pub links: &'a Links<()>,
    pub files: &'a attached::Attachments,
    pub plan: Plan,
    pub toggle: fn(&mut V, &mut Context<V>),
    pub attach: fn(&mut V, attached::Reading, &mut Context<V>),
    pub remove: fn(&mut V, &AttachmentId, &mut Context<V>),
}

impl<V: ModelHost> NewPrompt<'_, V> {
    pub(crate) fn surface<E: InteractiveElement + ParentElement + Styled + IntoElement>(
        &self,
        surface: E,
        planning: bool,
        host: &V,
        cx: &mut Context<V>,
    ) -> E {
        let (attach, toggle) = (self.attach, self.toggle);
        attached::takes_drops(surface, cx, move |t, paths, cx| attach(t, attached::from_paths(paths), cx))
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(V::select_model))
            .on_action(cx.listener(|t, _: &crate::ResetModel, _, cx| t.reset_model(cx)))
            .children(host.picker().map(|picker| Picker::popup(picker, cx)))
            .relative()
            .corners(PromptLayout::CORNER)
            .on_action(cx.listener(move |t, _: &TogglePlanMode, _, cx| toggle(t, cx)))
            .when(planning, |surface| surface.child(plan_mode::texture(PromptLayout::CORNER, cx)))
    }

    pub(crate) fn body<E: ParentElement>(
        &self,
        root: E,
        warning: Option<impl Into<gpui_kit::SharedString>>,
        actions: impl FnOnce(Div, &mut Context<V>) -> AnyElement,
        window: &Window,
        cx: &mut Context<V>,
    ) -> E {
        let group = match self.layout {
            PromptLayout::Chat => "composer-attachments",
            PromptLayout::NewWorkspace => "new-workspace-attachments",
        };
        let row = self.files.row(group, window, cx, self.remove);
        let (this, attach) = (cx.weak_entity(), self.attach);
        let area = self.field.writing_area(
            self.links,
            gpui_kit::component::Size::default(),
            Some(look::Space::Small),
            |field| {
                field.readonly(self.readonly).on_paste(move |item, _, cx| {
                    let Some(reading) = attached::pasted(item) else { return false };
                    this.update(cx, |host, cx| attach(host, reading, cx)).is_ok()
                })
            },
            window,
            cx,
        );
        Composer::new(area, self.bar(actions, window, cx))
            .attachments(row)
            .recording(self.field.dictation.read(cx))
            .new_prompt(root, self.layout, warning, window, cx)
    }

    fn bar(
        &self,
        actions: impl FnOnce(Div, &mut Context<V>) -> AnyElement,
        window: &Window,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let id = match self.layout {
            PromptLayout::NewWorkspace => "new-workspace-add",
            PromptLayout::Chat => "add",
        };
        let (size, top) = (look::ControlSize::Small, look::Space::Small);
        let bar = h_flex().w_full().px(look::Space::Medium).pb(look::Space::Medium).pt(top).gap(look::Space::Small);
        if let Some(controls) = dictation_ui::Field::controls(&self.field.dictation, size, window, cx) {
            return bar.child(controls).into_any_element();
        }
        let attach = self.attach;
        let focus = self.field.input.focus_handle(cx);
        let plus = plus_menu(id, self.plan, focus, cx, move |t, paths, cx| attach(t, attached::from_paths(paths), cx));
        actions(bar.child(plus), cx)
    }
}

/// Plan mode is asked for from `field`, where `Shift-Tab` is bound, so the item does as the key does and the menu finds
/// the key to show. However the menu closes, focus goes to the field.
fn plus_menu<T, A>(
    id: &'static str,
    plan: Plan,
    field: FocusHandle,
    cx: &mut Context<T>,
    attach: A,
) -> impl IntoElement + use<T, A>
where
    T: 'static,
    A: Fn(&mut T, Vec<PathBuf>, &mut Context<T>) + Clone + 'static,
{
    let this = cx.weak_entity();
    look::icon_button(id, look::ButtonKind::Borderless, look::ControlSize::Small, IconName::Plus)
        .accessibility_label(PLUS_LABEL)
        .tooltip(PLUS_LABEL)
        .menu(Anchor::BottomLeft, move |menu, _, _| {
            let (this, attach) = (this.clone(), attach.clone());
            let files = look::menu_row("Attach files…").icon(Lucide::Paperclip).on_choose(move |_, cx| {
                let _ = this.update(cx, |_, cx| attached::pick(cx, attach.clone()));
            });
            let planning = look::menu_row(plan_mode::LABEL)
                .icon(Lucide::Map)
                .chosen(plan == Plan::On)
                .off(plan == Plan::Unavailable)
                .key(Box::new(TogglePlanMode));
            menu.keys_from(field.clone()).row(files).row(planning)
        })
}

/// The popup holds tentative edits. A level shortcut and a finished pick take the same path back to the draft.
pub(crate) trait ModelHost: Sized + 'static {
    fn model_target(&self) -> Target;

    fn picker(&self) -> Option<&Entity<Picker>>;
    fn set_picker(&mut self, picker: Option<Entity<Picker>>);
    fn choices(&self, cx: &App) -> Choices;
    fn field(&self) -> &MessageEditor;
    fn apply(&mut self, pick: Pick, cx: &mut Context<Self>);
    fn reset_model(&mut self, cx: &mut Context<Self>);
    fn manage(&self, level: Option<protocol::model_scale::ScaleLevelId>, cx: &mut Context<Self>);
    fn models_hub(&self) -> &client_core::Hub;

    fn can_choose_model(&self) -> bool {
        true
    }

    fn reveal_levels(&mut self, _cx: &mut Context<Self>) {}

    fn showing_levels(&self) -> bool {
        false
    }

    fn switching_note(&self, _cx: &App) -> Option<String> {
        None
    }

    fn picker_width(&self, window: &Window, _cx: &App) -> Pixels {
        window.viewport_size().width - look::Space::Large.size() * 2.0
    }

    fn select_model(&mut self, action: &ChooseModel, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_choose_model() {
            return;
        }
        let choices = self.choices(cx);
        if *action == ChooseModel::Search {
            let this = cx.weak_entity();
            let width = self.picker_width(window, cx);
            let picker = cx.new(|cx| {
                Picker::new(choices, self.model_target(), width, window, cx, move |decision, window, cx| {
                    let _ = this.update(cx, |host, cx| host.finish(decision, window, cx));
                })
            });
            self.set_picker(Some(picker));
            cx.notify();
            return;
        }
        if window.last_input_was_keyboard() {
            self.reveal_levels(cx);
        }
        if let Some(pick) = choices.level_pick(action) {
            self.finish(Decision::Apply(pick), window, cx);
        }
    }

    fn finish(&mut self, decision: Decision, window: &mut Window, cx: &mut Context<Self>) {
        if let Decision::Retry(key) = decision {
            client_ui::FollowedModels::refresh(self.models_hub(), key);
            return;
        }
        self.set_picker(None);
        self.field().input.focus_handle(cx).focus(window, cx);
        match decision {
            Decision::Apply(pick) => self.apply(pick, cx),
            Decision::Manage(level) => self.manage(level, cx),
            Decision::Cancel | Decision::Retry(_) => {}
        }
        cx.notify();
    }

    fn model_control(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let choices = self.choices(cx);
        let mut control = choices.control(self.model_target(), self.picker().is_some());
        control.preview = self.showing_levels();
        if let Some(picker) = self.picker() {
            let width = self.picker_width(window, cx);
            let switching = self.switching_note(cx);
            picker.update(cx, |p, cx| p.update(choices, width, switching, cx));
        }
        let this = cx.weak_entity();
        let select = move |action, w: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |t, cx| t.select_model(&action, w, cx));
        };
        let choose = select.clone();
        control.draw(
            window,
            cx,
            move |i, w, cx| choose(ChooseModel::At(i), w, cx),
            move |w, cx| {
                select(ChooseModel::Search, w, cx);
            },
        )
    }
}
