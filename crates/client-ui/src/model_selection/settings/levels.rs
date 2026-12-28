use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{Anchor, Context, Div, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use look::{ButtonKind, ControlSize, RowSize, Space};
use protocol::model_scale::ModelPreferences;

use super::super::picker::{detail, heading, number};
use super::page::{icon, label};
use super::{Editor, Page};

impl Editor {
    pub(super) fn level_list(&self, w: &Window, cx: &Context<Self>) -> Div {
        let rows = self.prefs.levels.iter().enumerate().map(|(i, level)| {
            let selected = level.id == self.selected && !self.narrow();
            let first = self.all.default_at(level);
            let name = first.map_or_else(|| "No model".to_owned(), |c| self.all.model(c));
            let effort = first.and_then(|c| self.all.effort(c));
            let others = self.all.shown(level).count().saturating_sub(1);
            let id = level.id;
            look::list_row(("edit-level", i), RowSize::Large)
                .listed(format!("Level {}, {}", i + 1, self.all.default_title(level)))
                .chosen(selected)
                .child(number(i + 1, selected, w, cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(label(name, w).truncate())
                        .children(effort.map(|e| detail(e, w, cx).truncate())),
                )
                .when(others > 0, |v| v.child(detail(format!("+{others}"), w, cx)))
                .when(self.narrow(), |v| v.child(icon(Glyph::ChevronRight, w)))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.selected = id;
                    t.show(Page::Detail, cx);
                }))
        });
        let list = v_flex()
            .gap(Space::XSmall)
            .child(heading(w).child(detail("Level defaults", w, cx)))
            .children(rows)
            .when(self.prefs.levels.len() < ModelPreferences::MAX_LEVELS, |v| {
                v.child(
                    h_flex().pt(Space::Small).child(
                        look::button("add-level", ButtonKind::Quiet, ControlSize::Small, "Add level…")
                            .icon(Glyph::Plus)
                            .off(self.saving())
                            .on_click(cx.listener(|t, _, _, cx| t.change_length(t.prefs.levels.len(), false, cx))),
                    ),
                )
            });
        v_flex().gap(Space::Large).child(self.start_button(w, cx)).child(list)
    }

    fn start_button(&self, w: &Window, cx: &Context<Self>) -> impl gpui_kit::IntoElement {
        let at = self.prefs.levels.iter().position(|l| l.id == self.prefs.start_level_id).unwrap_or(0);
        let value = format!("Level {}", at + 1);
        let muted = look::colors(cx).text_muted;
        let content = h_flex()
            .gap(Space::Small)
            .flex_1()
            .min_w_0()
            .child(icon(Glyph::Settings2, w).text_color(muted))
            .child(v_flex().flex_1().min_w_0().gap(Space::XSmall).child(label("New workspaces", w)).child(detail(
                value.clone(),
                w,
                cx,
            )))
            .child(icon(Glyph::ChevronDown, w).text_color(muted));
        let row = look::list_row("model-start", RowSize::Large)
            .button(format!("New workspaces, {value}"))
            .wraps()
            .child(content);
        let menu = self.start_menu(w, cx);
        gpui_kit::base::Popover::new("starting-levels")
            .anchor(Anchor::TopLeft)
            .offset(Space::XSmall.size())
            .trigger_with(move |open, _, _| row.chosen(open).into_any_element())
            .open(self.start_open)
            .on_open_change(cx.listener(|t, open, _, cx| {
                t.start_open = *open;
                cx.notify();
            }))
            .content(move |_, _, _| menu)
    }

    fn start_menu(&self, w: &Window, cx: &Context<Self>) -> Div {
        let preview = self.preview.workspace.as_ref();
        let title =
            preview.map_or_else(|| "Level and first choice".to_owned(), |(name, _)| format!("Preview on {name}"));
        let rows = self.prefs.levels.iter().enumerate().map(|(i, level)| {
            let id = level.id;
            let selected = id == self.prefs.start_level_id;
            let choice = match preview {
                Some((_, choices)) => self
                    .prefs
                    .resolve(id, |a| choices.models(a))
                    .and_then(|p| level.choices.iter().find(|c| c.matches(&p))),
                None => self.all.default_at(level),
            };
            let name = choice.map_or_else(|| "Unavailable".into(), |c| self.all.title(c));
            look::list_row(("start-at-level", i), RowSize::Regular)
                .listed(format!("Level {}, {name}", i + 1))
                .chosen(selected)
                .off(self.saving())
                .child(number(i + 1, selected, w, cx))
                .child(label(name, w).flex_1().min_w_0().truncate())
                .children(choice.map(|c| detail(self.all.name(c.agent).to_owned(), w, cx)))
                .on_click(cx.listener(move |t, _, _, cx| {
                    t.start_open = false;
                    t.edit(cx, |p| p.start_level_id = id);
                    cx.notify();
                }))
        });
        look::over(cx)
            .w(px(328.0))
            .p(look::ROWS_INSET)
            .child(v_flex().gap(Space::XSmall).child(heading(w).child(detail(title, w, cx).truncate())).children(rows))
    }
}
