//! A chat's plan mode is the hub's, and the dialog's stays in the dialog until the workspace is made, so each place
//! says whether it's on and handles [`TogglePlanMode`] itself.

use std::path::PathBuf;

use client_ui::model_selection::{Choices, ChooseModel, Decision, Pick, Picker, Target};
use client_ui::references::Links;
use client_ui::{MessageEditor, plan_mode};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Anchor, AnyElement, App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable as _, InteractiveElement,
    IntoElement, ParentElement, Pixels, StatefulInteractiveElement as _, Styled, TestSupportExt as _, Window, div, px,
};
use look::{Shaped as _, Typeset as _};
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

#[derive(Clone, Copy)]
pub(crate) enum Layout {
    Chat,
    NewWorkspace,
}

/// A new prompt needs the editor, attachments and a bar of actions. For a note or a queued edit,
/// use [`MessageEditor`] alone and let the surrounding view handle submission.
pub(crate) struct Composer<'a, V> {
    pub layout: Layout,
    pub field: &'a MessageEditor,
    pub links: &'a Links<()>,
    pub files: &'a attached::Attachments,
    pub plan: Plan,
    pub toggle: fn(&mut V, &mut Context<V>),
    pub attach: fn(&V, attached::Reading, &mut Context<V>),
    pub remove: fn(&mut V, &AttachmentId, &mut Context<V>),
}

impl<V: ModelHost> Composer<'_, V> {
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
            .corners(look::Corner::Card)
            .on_action(cx.listener(move |t, _: &TogglePlanMode, _, cx| toggle(t, cx)))
            .when(planning, |surface| surface.child(plan_mode::texture(look::Corner::Card, cx)))
    }

    pub(crate) fn body<E: ParentElement>(
        &self,
        root: E,
        warning: Option<impl Into<gpui_kit::SharedString>>,
        actions: impl FnOnce(Div, &mut Context<V>) -> AnyElement,
        window: &Window,
        cx: &mut Context<V>,
    ) -> E {
        let dialog = matches!(self.layout, Layout::NewWorkspace);
        let (group, pad) = if dialog {
            ("new-workspace-attachments", look::Space::Small)
        } else {
            ("composer-attachments", look::Space::Medium)
        };
        let tiles = self.files.tiles(group, window, cx, self.remove).map(|tiles| tiles.px(pad).pt(pad));
        let (this, attach) = (cx.weak_entity(), self.attach);
        let area = self.field.writing_area(
            self.links,
            gpui_kit::component::Size::default(),
            Some(look::Space::Small),
            |field| {
                field.on_paste(move |item, _, cx| {
                    let Some(reading) = attached::pasted(item) else { return false };
                    this.update(cx, |host, cx| attach(host, reading, cx)).is_ok()
                })
            },
            window,
            cx,
        );
        // Seven lines in the dialog and four under a chat, shared with tentative words.
        let area = if dialog {
            area.id("new-workspace-writing").test_support().min_h(px(164.0)).into_any_element()
        } else {
            area.min_h(px(104.0)).into_any_element()
        };
        let warning = warning.map(|text| {
            let text = text.into();
            div()
                .id("composer-warning")
                .test_support()
                .aria_label(text.clone())
                .px(pad)
                .when(!dialog, |v| v.pt(pad))
                .typeset(look::Type::Detail, window)
                .text_color(look::colors(cx).text_muted)
                .child(text)
        });
        // Keep the queue hint clear of the level track that opens above the chat toolbar.
        let root = root.children(tiles);
        let root = if dialog { root.child(area).children(warning) } else { root.children(warning).child(area) };
        root.child(self.bar(actions, window, cx)).child(self.field.dictation.read(cx).edge())
    }

    fn bar(
        &self,
        actions: impl FnOnce(Div, &mut Context<V>) -> AnyElement,
        window: &Window,
        cx: &mut Context<V>,
    ) -> AnyElement {
        let (id, size, top) = if matches!(self.layout, Layout::NewWorkspace) {
            ("new-workspace-add", look::ControlSize::Regular, look::Space::XSmall)
        } else {
            ("add", look::ControlSize::Small, look::Space::Small)
        };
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
    const TARGET: Target;

    fn picker(&self) -> Option<&Entity<Picker>>;
    fn set_picker(&mut self, picker: Option<Entity<Picker>>);
    fn choices(&self, cx: &App) -> Choices;
    fn field(&self) -> &MessageEditor;
    fn apply(&mut self, pick: Pick, cx: &mut Context<Self>);
    fn reset_model(&mut self, cx: &mut Context<Self>);
    fn manage(&self, level: Option<protocol::model_scale::ScaleLevelId>, cx: &mut Context<Self>);
    fn models_hub(&self) -> &client_core::Hub;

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
        let choices = self.choices(cx);
        if *action == ChooseModel::Search {
            let this = cx.weak_entity();
            let width = self.picker_width(window, cx);
            let picker = cx.new(|cx| {
                Picker::new(choices, Self::TARGET, width, window, cx, move |decision, window, cx| {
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
            client_ui::FollowedModels::refresh(self.models_hub(), key, cx);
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
        let mut control = choices.control(Self::TARGET, self.picker().is_some());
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
