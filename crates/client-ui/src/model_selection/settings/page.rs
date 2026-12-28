use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, Context, Div, IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};
use look::{
    BadgeKind, ButtonKind, ControlSize, IconSize, IconSizing as _, Lined as _, Side, Space, Type, Typeset as _,
};

use super::super::EmptyControl;
use super::super::picker::{detail, grow};
use super::changes::restored;
use super::{Editor, Page};

pub(super) fn label(words: impl Into<SharedString>, w: &Window) -> Div {
    div().typeset(Type::Body, w).emphasis().child(words.into())
}

pub(super) fn icon(glyph: Glyph, w: &Window) -> Icon {
    Icon::new(glyph).sized(IconSize::Regular, w)
}

pub(super) fn copy(name: &'static str, text: impl Into<SharedString>, w: &Window, cx: &App) -> Div {
    v_flex().gap(Space::XSmall).child(label(name, w)).child(detail(text, w, cx))
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = v_flex().w_full().min_w_0().gap(Space::XLarge).typeset(Type::Body, w);
        let page = page.when_some(self.error.clone(), |v, n| v.child(detail(n, w, cx)));
        match &self.page {
            Page::Speeds => return page.child(self.speeds(w, cx)),
            Page::Length(change) => return page.child(self.length_form(change, w, cx)),
            Page::Detail | Page::Assign(..) if self.narrow() => {
                return page
                    .child(Self::title_under(format!("Level {}", self.at() + 1), w, cx))
                    .child(self.body(w, cx));
            }
            Page::Levels | Page::Detail | Page::Assign(..) => {}
        }
        let page = page.child(Self::title("Models", w));
        let waiting = match self.all.empty_state() {
            EmptyControl::Choose => None,
            EmptyControl::Loading => Some("Loading models…"),
            EmptyControl::NoAgents => Some("Connect an account in Agents to choose its models."),
        };
        if let Some(waiting) = waiting {
            return page.child(look::nothing_to_show(waiting));
        }
        let levels = self.level_list(w, cx);
        let columns = if self.narrow() {
            levels
        } else {
            h_flex()
                .items_stretch()
                .gap(Space::XLarge)
                .child(levels.flex_none().w(px(226.0)).pr(Space::Large).line_right(cx))
                .child(self.body(w, cx).flex_1().min_w_0())
        };
        page.child(self.header(w, cx).pb(Space::Large).line_under(cx)).child(columns).child(self.speed_link(w, cx))
    }
}

impl Editor {
    fn body(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        if let Page::Assign(picker, _) = &self.page { v_flex().child(picker.clone()) } else { self.model_rows(w, cx) }
    }

    fn title(title: impl Into<SharedString>, w: &Window) -> Div {
        div().typeset(Type::PageTitle, w).child(title.into())
    }

    /// For what opens over the levels, with the way back to them.
    pub(super) fn title_under(title: impl Into<SharedString>, w: &Window, cx: &Context<Self>) -> Div {
        let button = look::button("models-back", ButtonKind::Quiet, ControlSize::Small, "Models")
            .stands_out(&[Side::Left])
            .after(icon(Glyph::ChevronRight, w))
            .on_click(cx.listener(|t, _, _, cx| t.back(cx)));
        h_flex().gap(Space::Small).child(button).child(Self::title(title, w))
    }

    fn header(&self, w: &Window, cx: &Context<Self>) -> Div {
        let custom = self.prefs.custom;
        let source = if custom { "Custom" } else { "Roundhouse" };
        let title = h_flex()
            .gap(Space::Small)
            .child(label("Intelligence levels", w))
            .child(look::badge(BadgeKind::Plain, source));
        let help = h_flex().flex_wrap().gap(Space::Small).min_h(ControlSize::Regular.height(w));
        let help = if custom {
            help.child(detail("You manage this scale.", w, cx)).child(
                look::button("restore-levels", ButtonKind::Borderless, ControlSize::Small, "Use Roundhouse levels…")
                    .off(self.saving())
                    .on_click(cx.listener(|t, _, w, cx| {
                        let this = cx.weak_entity();
                        let original = t.prefs.clone();
                        look::open_dialog(w, cx, move |_, _| Self::restore_dialog(&original, &this));
                    })),
            )
        } else {
            help.child(detail("Editing a level creates a custom copy and stops automatic updates.", w, cx))
        };
        v_flex().gap(Space::XSmall).child(title).child(help)
    }

    pub(super) fn restore_dialog(
        original: &protocol::model_scale::ModelPreferences,
        this: &gpui_kit::WeakEntity<Self>,
    ) -> look::Dialog {
        let next = restored(original);
        let start = next.levels.iter().position(|l| l.id == next.start_level_id).unwrap_or(0) + 1;
        let note = if original.start_level_id == next.start_level_id {
            format!("New workspaces will start at level {start}.")
        } else {
            format!("Your starting level is custom. New workspaces will return to level {start}.")
        };
        let this = this.clone();
        look::dialog("Replace your custom levels?")
            .careful()
            .lead("Roundhouse will manage your levels again. Your custom scale will be discarded.")
            .child(format!("{note} Existing chats and model speeds stay the same."))
            .closes(look::button("cancel-restore", ButtonKind::Edged, ControlSize::Regular, "Cancel"))
            .confirms(look::button("reset-levels", ButtonKind::Removes, ControlSize::Regular, "Replace levels"))
            .on_confirm(move |_, cx| {
                let _ = this.update(cx, |t, cx| t.save(next.clone(), cx));
                true
            })
    }

    fn speed_link(&self, w: &Window, cx: &Context<Self>) -> Div {
        let text = if self.narrow() {
            "Set a speed for each model and agent."
        } else {
            "Set a speed for each model and agent. It applies at every effort."
        };
        h_flex().line_over(cx).pt(Space::XLarge).child(copy("Model speeds", text, w, cx)).child(grow()).child(
            look::button("manage-speeds", ButtonKind::Quiet, ControlSize::Regular, "Manage speeds")
                .after(icon(Glyph::ChevronRight, w))
                .stands_out(&[Side::Right])
                .on_click(cx.listener(|t, _, _, cx| t.show(Page::Speeds, cx))),
        )
    }
}
