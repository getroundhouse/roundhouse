use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, Context, Div, ParentElement as _, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, Lined as _, RowSize, Space};
use protocol::model_scale::{ModelPreferences, ScaleLevel};

use super::super::picker::{detail, grow, number};
use super::editor::Length;
use super::page::{copy, label};
use super::{Assignment, Editor, Page};

impl Length {
    pub(super) fn after(&self, prefs: &ModelPreferences) -> ModelPreferences {
        let mut next = prefs.clone();
        if self.removing {
            next.levels.remove(self.index);
        } else if let Some(choice) = &self.choice {
            Assignment::New(self.index).apply(&mut next, choice.clone());
        }
        if let Some(start) = self.start {
            next.start_level_id = start;
        }
        next.custom = true;
        next
    }
}

impl Editor {
    pub(super) fn change_length(&mut self, index: usize, removing: bool, cx: &mut Context<Self>) {
        let start = self.prefs.start_level_id;
        let replacing = removing && self.prefs.levels[index].id == start;
        self.show(Page::Length(Length { index, removing, choice: None, start: (!replacing).then_some(start) }), cx);
    }

    pub(super) fn length_form(&self, form: &Length, w: &Window, cx: &Context<Self>) -> Div {
        let next = form.after(&self.prefs);
        let (title, action, kind) = if form.removing {
            (format!("Remove level {}", form.index + 1), "Remove level", ButtonKind::Removes)
        } else {
            ("Add a level".into(), "Add level", ButtonKind::Main)
        };
        let button = look::button("confirm-length", kind, ControlSize::Regular, action)
            .off(self.saving() || !next.valid() || (!form.removing && form.choice.is_none()))
            .on_click(cx.listener(|t, _, _, cx| {
                let Page::Length(form) = &t.page else { return };
                let next = form.after(&t.prefs);
                let target = next.levels[form.index.min(next.levels.len() - 1)].id;
                t.show(Page::Detail, cx);
                t.select_after_save = Some(target);
                t.save(next, cx);
            }));
        let head = if form.removing {
            let level = &self.prefs.levels[form.index];
            let names = self.all.shown(level).map(|i| self.all.title(&level.choices[i])).collect::<Vec<_>>();
            copy(
                "Leaving the scale",
                format!("{} will still appear in Models when available.", names.join(", ")),
                w,
                cx,
            )
        } else {
            self.position(form, w, cx)
        };
        v_flex()
            .gap(Space::XLarge)
            .child(Self::title_under(title, w, cx))
            .child(head)
            .when(form.removing || form.choice.is_some(), |v| v.child(self.renumbered(&next.levels, w, cx)))
            .child(self.replacement(form, &next, w, cx))
            .child(
                h_flex()
                    .flex_wrap()
                    .line_over(cx)
                    .pt(Space::XLarge)
                    .gap(Space::Medium)
                    .child(detail("Existing chats and queued prompts keep their models.", w, cx))
                    .child(grow())
                    .child(
                        look::button("cancel-length", ButtonKind::Quiet, ControlSize::Small, "Cancel")
                            .on_click(cx.listener(|t, _, _, cx| t.back(cx))),
                    )
                    .child(button),
            )
    }

    fn position(&self, form: &Length, w: &Window, cx: &Context<Self>) -> Div {
        let selected = form.index;
        let count = self.prefs.levels.len();
        let name = move |i| if i == count { format!("After level {count}") } else { format!("Before level {}", i + 1) };
        let this = cx.weak_entity();
        let position = look::button("insert-position", ButtonKind::Outlined, ControlSize::Regular, name(selected))
            .menu(Anchor::TopLeft, move |mut menu, _, _| {
                for i in 0..=count {
                    let this = this.clone();
                    menu = menu.row(look::menu_row(name(i)).chosen(i == selected).on_choose(move |_, cx| {
                        let _ = this.update(cx, |t, cx| {
                            if let Page::Length(change) = &mut t.page {
                                change.index = i;
                                cx.notify();
                            }
                        });
                    }));
                }
                menu
            });
        let model = form.choice.as_ref().map_or_else(
            || "Choose model…".to_owned(),
            |c| format!("{} · {}", self.all.title(c), self.all.name(c.agent)),
        );
        let pick = look::button("new-level-model", ButtonKind::Outlined, ControlSize::Regular, model)
            .on_click(cx.listener(move |t, _, w, cx| t.assign(Assignment::New(selected), w, cx)));
        h_flex()
            .flex_wrap()
            .gap(Space::XLarge)
            .child(v_flex().gap(Space::Small).child(label("Position", w)).child(position))
            .child(v_flex().gap(Space::Small).child(label("Default model", w)).child(pick))
    }

    fn replacement(&self, form: &Length, next: &ModelPreferences, w: &Window, cx: &Context<Self>) -> Div {
        let mut options = Vec::new();
        let mut value = "Choose a level…".to_owned();
        for (i, l) in next.levels.iter().enumerate() {
            let title = format!("Level {} · {}", i + 1, self.all.default_title(l));
            let chosen = form.start == Some(l.id);
            if chosen {
                value.clone_from(&title);
            }
            options.push((l.id, title, chosen));
        }
        let this = cx.weak_entity();
        let choose = look::button("replacement-level", ButtonKind::Outlined, ControlSize::Regular, value).menu(
            Anchor::TopLeft,
            move |mut menu, _, _| {
                for (id, title, chosen) in options.clone() {
                    let this = this.clone();
                    menu = menu.row(look::menu_row(title).chosen(chosen).on_choose(move |_, cx| {
                        let _ = this.update(cx, |t, cx| {
                            if let Page::Length(change) = &mut t.page {
                                change.start = Some(id);
                                cx.notify();
                            }
                        });
                    }));
                }
                menu
            },
        );
        let note = if form.start.is_none() {
            format!("Choose a new starting level before removing level {}.", form.index + 1)
        } else {
            "Follow the selected level as its number changes.".into()
        };
        h_flex()
            .flex_wrap()
            .justify_between()
            .gap(Space::Medium)
            .child(copy("New workspaces", note, w, cx))
            .child(choose)
    }

    fn renumbered(&self, next: &[ScaleLevel], w: &Window, cx: &Context<Self>) -> Div {
        let old = &self.prefs.levels;
        let head = h_flex()
            .line_under(cx)
            .pb(Space::Small)
            .gap(Space::Medium)
            .child(detail("Level", w, cx).w(px(64.0)))
            .child(detail("Now", w, cx).flex_1())
            .child(detail("After this change", w, cx).flex_1());
        let title = |l: Option<&ScaleLevel>| l.map_or_else(|| "—".to_owned(), |l| self.all.default_title(l));
        let rows = (0..old.len().max(next.len())).filter(|&i| old.get(i) != next.get(i)).map(|i| {
            h_flex()
                .line_under(cx)
                .gap(Space::Medium)
                .h(RowSize::Large.height(w))
                .child(h_flex().w(px(64.0)).child(number(i + 1, false, w, cx)))
                .child(detail(title(old.get(i)), w, cx).flex_1().min_w_0().truncate())
                .child(label(title(next.get(i)), w).flex_1().min_w_0().truncate())
        });
        v_flex().child(head).children(rows)
    }
}
