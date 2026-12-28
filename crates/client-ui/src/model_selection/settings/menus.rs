use gpui_kit::assets::IconName as Glyph;
use gpui_kit::{Anchor, Context, WeakEntity, Window};
use look::{ButtonKind, ControlSize, Menu, MenuButton, MenuRow};
use protocol::model::Rev;
use protocol::model_scale::{ModelPreferences, ScaleLevelId};

use super::changes::reorder;
use super::{Assignment, Editor, Page};

#[derive(Clone)]
struct Actions {
    editor: WeakEntity<Editor>,
    rev: Rev,
    selected: ScaleLevelId,
    at: usize,
}

impl Actions {
    fn new(editor: &Editor, cx: &Context<Editor>) -> Self {
        Self { editor: cx.weak_entity(), rev: editor.prefs.rev, selected: editor.selected, at: editor.at() }
    }

    fn item(
        &self,
        title: impl Into<gpui_kit::SharedString>,
        action: impl Fn(&mut Editor, usize, &mut Window, &mut Context<Editor>) + 'static,
    ) -> MenuRow {
        let this = self.clone();
        look::menu_row(title).on_choose(move |w, cx| {
            let _ = this.editor.update(cx, |t, cx| {
                if t.prefs.rev == this.rev && t.selected == this.selected && !t.saving() {
                    action(t, this.at, w, cx);
                }
            });
        })
    }

    fn move_model(&self, name: &'static str, from: usize, to: usize) -> MenuRow {
        self.item(name, move |t, at, _, cx| t.edit(cx, |p| reorder(&mut p.levels[at].choices, from, to)))
    }

    fn move_level(&self, to: usize) -> MenuRow {
        self.item(format!("Move to level {}", to + 1), move |t, at, _, cx| {
            t.edit(cx, |p| reorder(&mut p.levels, at, to));
        })
    }

    /// `shown` is where the rows’ choices are in the saved order.
    fn choices(&self, mut menu: Menu, row: usize, shown: &[usize], levels: usize) -> Menu {
        let (i, count) = (shown[row], shown.len());
        if row > 0 {
            menu = menu.row(self.move_model("Make default", i, 0));
        }
        if row > 1 {
            menu = menu.row(self.move_model("Move up", i, shown[row - 1]));
        }
        if let Some(&next) = shown.get(row + 1) {
            menu = menu.row(self.move_model("Move down", i, next));
        }
        if count > 1 {
            menu = menu.separator();
        }
        menu = menu.row(self.item("Edit model…", move |t, at, w, cx| t.assign(Assignment::Edit(at, i), w, cx)));
        if count > 1 {
            menu = menu.row(
                self.item("Remove from level", move |t, at, _, cx| {
                    t.edit(cx, |p| {
                        p.levels[at].choices.remove(i);
                    });
                })
                .removes(),
            );
            if levels > 1 {
                menu = menu.separator().label("Move to level");
                for to in (0..levels).filter(|j| *j != self.at) {
                    menu = menu.row(self.item(format!("Level {}", to + 1), move |t, at, _, cx| {
                        let choice = t.prefs.levels[at].choices[i].clone();
                        t.selected = t.prefs.levels[to].id;
                        t.show(Page::Detail, cx);
                        t.edit(cx, |p| {
                            Assignment::Add(to).apply(p, choice);
                        });
                    }));
                }
            }
        }
        menu
    }

    fn levels(&self, mut menu: Menu, count: usize) -> Menu {
        if count < ModelPreferences::MAX_LEVELS {
            menu = menu
                .row(self.item("Insert level above…", |t, at, _, cx| t.change_length(at, false, cx)))
                .row(self.item("Insert level below…", |t, at, _, cx| t.change_length(at + 1, false, cx)));
            if count > 1 {
                menu = menu.separator();
            }
        }
        if self.at > 0 {
            menu = menu.row(self.move_level(self.at - 1));
        }
        if self.at + 1 < count {
            menu = menu.row(self.move_level(self.at + 1));
        }
        if count > 1 {
            menu = menu.separator().row(
                self.item(format!("Remove level {}…", self.at + 1), |t, at, _, cx| t.change_length(at, true, cx))
                    .removes(),
            );
        }
        menu
    }
}

impl Editor {
    pub(super) fn model_menu(&self, row: usize, cx: &Context<Self>) -> MenuButton {
        let actions = Actions::new(self, cx);
        let shown = self.all.shown(&self.prefs.levels[actions.at]).collect::<Vec<_>>();
        let levels = self.prefs.levels.len();
        look::icon_button(("model-actions", row), ButtonKind::Quiet, ControlSize::Small, Glyph::Ellipsis)
            .tooltip("Model actions")
            .off(self.saving())
            .menu(Anchor::TopRight, move |menu, _, _| actions.choices(menu, row, &shown, levels))
    }

    pub(super) fn level_menu(&self, cx: &Context<Self>) -> MenuButton {
        let actions = Actions::new(self, cx);
        let count = self.prefs.levels.len();
        look::icon_button("level-actions", ButtonKind::Quiet, ControlSize::Small, Glyph::Ellipsis)
            .tooltip("Level actions")
            .off(self.saving())
            .menu(Anchor::TopRight, move |menu, _, _| actions.levels(menu, count))
    }
}

#[cfg(feature = "testing")]
impl Editor {
    pub(super) fn shown_menu(&self, level: bool, w: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyView {
        let actions = Actions::new(self, cx);
        let shown = self.all.shown(&self.prefs.levels[actions.at]).collect::<Vec<_>>();
        let levels = self.prefs.levels.len();
        look::shown_menu(
            w,
            cx,
            move |m, _, _| if level { actions.levels(m, levels) } else { actions.choices(m, 1, &shown, levels) },
        )
    }
}
