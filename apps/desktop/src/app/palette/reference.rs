use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown, MovePageDown, MovePageUp, MoveUp};
use gpui_kit::component::{IconName, h_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ListAlignment, ListState,
    ParentElement as _, Pixels, Render, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window, div,
    list, px,
};
use look::{ControlSize, FieldKind, Lined as _, RowSize, Space, Type, Typeset as _};

use super::controls::{detail, icon, key, matched};
use crate::keys::catalog::{Section, catalog};
use crate::keys::search::{Row, results};

struct Reference {
    sections: Vec<Section>,
    field: Entity<InputState>,
    query: String,
    rows: Vec<Row>,
    scroll: ListState,
}

pub(crate) fn open_shortcuts(window: &mut Window, cx: &mut App) {
    if look::dialog_open(window, cx) {
        return;
    }
    let field = cx.new(|cx| InputState::new(window, cx).placeholder("Search by action or key"));
    let reference = cx.new(|cx| {
        cx.subscribe(&field, |view: &mut Reference, input, event, cx| {
            if matches!(event, InputEvent::Change) {
                input.read(cx).value().trim().clone_into(&mut view.query);
                view.rows = results(&view.sections, &view.query);
                view.scroll.reset(view.rows.len());
                cx.notify();
            }
        })
        .detach();
        let sections = catalog(cx);
        let rows = results(&sections, "");
        let scroll = ListState::new(rows.len(), ListAlignment::Top, px(100.0));
        Reference { sections, field: field.clone(), query: String::new(), rows, scroll }
    });
    look::open_plain_dialog(window, cx, move |window, _| {
        let width = px(608.0).min(window.viewport_size().width - Space::Large.size() * 2.0);
        look::plain_dialog(reference.clone(), width).on_confirm(|_, _| false)
    });
    field.update(cx, |input, cx| input.focus(window, cx));
}

impl Reference {
    fn scroll(&self, delta: Pixels, cx: &mut Context<Self>) {
        self.scroll.scroll_by(delta);
        cx.stop_propagation();
        cx.notify();
    }

    fn height(&self, index: usize, window: &Window) -> Pixels {
        match self.rows[index] {
            Row::Heading(_) => RowSize::Regular.height(window) + Space::XSmall.size(),
            Row::Shortcut(..) if matches!(self.rows.get(index + 1), Some(Row::Shortcut(..))) => {
                RowSize::Small.height(window)
            }
            Row::Shortcut(..) => RowSize::Small.height(window) + Space::Medium.size(),
            Row::Note(_) => Type::Detail.default_lines(window) + Space::Medium.size() * 2.0,
        }
    }

    fn row(&self, index: usize, window: &Window, cx: &App) -> gpui_kit::AnyElement {
        let height = self.height(index, window);
        let row = h_flex().w_full().h(height).gap(Space::Small).px(Space::Large);
        match self.rows[index] {
            Row::Heading(i) => {
                let group = &self.sections[i];
                row.line_over(cx)
                    .pt(Space::XSmall)
                    .child(icon(group.icon, window, cx))
                    .child(detail(window, cx).emphasis().child(matched(group.title, &self.query, cx)))
                    .into_any_element()
            }
            Row::Shortcut(i, j) => {
                let entry = &self.sections[i].rows[j];
                let labels =
                    entry.keys.iter().map(|s| look::Key::parts(s, cx.platform_info().os).concat()).collect::<Vec<_>>();
                row.pb(height - RowSize::Small.height(window))
                    .id(("shortcut", index))
                    .aria_label(format!("{}, {}", entry.name, labels.join(" or ")))
                    .test_support()
                    .child(div().ml(Space::XLarge).min_w_0().flex_1().truncate().child(matched(
                        &entry.name,
                        &self.query,
                        cx,
                    )))
                    .children(entry.keys.iter().cloned().map(key))
                    .into_any_element()
            }
            Row::Note(text) => row.line_over(cx).child(detail(window, cx).truncate().child(text)).into_any_element(),
        }
    }
}

impl Render for Reference {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = look::field("shortcut-search", &self.field, FieldKind::Bare, ControlSize::Large)
            .icon(IconName::Search)
            .accessibility_label("Search by action or key")
            .grows();
        let heading = h_flex()
            .gap(Space::Small)
            .px(Space::Large)
            .pt(Space::Large)
            .typeset(Type::Heading, window)
            .child(icon(Lucide::Keyboard, window, cx))
            .child("Keyboard shortcuts");
        let header = h_flex()
            .pl(Space::XSmall)
            .pr(Space::Large)
            .py(Space::Medium)
            .gap(Space::Small)
            .child(field)
            .child(key("escape"));
        let line = RowSize::Small.height(window);
        let available = (window.viewport_size().height * 0.8 - px(100.0)).clamp(line, line * 20.0);
        let mut page = px(0.0);
        for index in 0..self.rows.len() {
            let next = page + self.height(index, window);
            if next > available && index > 0 {
                break;
            }
            page = next;
        }
        let body = if self.rows.is_empty() {
            div().line_over(cx).p(Space::Large).child(look::nothing_to_show("No matching shortcuts")).into_any_element()
        } else {
            list(self.scroll.clone(), cx.processor(|view, index, window, cx| view.row(index, window, cx)))
                .h(page)
                .w_full()
                .into_any_element()
        };
        look::over(cx)
            .id("keyboard-shortcuts")
            .test_support()
            .w_full()
            .flex()
            .flex_col()
            .typeset(Type::Body, window)
            .capture_action(cx.listener(move |t, _: &MoveDown, _, cx| t.scroll(line, cx)))
            .capture_action(cx.listener(move |t, _: &MoveUp, _, cx| t.scroll(-line, cx)))
            .capture_action(cx.listener(move |t, _: &MovePageUp, _, cx| t.scroll(-page, cx)))
            .capture_action(cx.listener(move |t, _: &MovePageDown, _, cx| t.scroll(page, cx)))
            .child(heading)
            .child(header)
            .child(body)
    }
}
