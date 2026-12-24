use gpui_kit::assets::IconName as Glyph;
use gpui_kit::component::input::{InputEvent, InputState, MoveDown, MoveUp};
use gpui_kit::component::{Icon, IconName, v_flex};
use gpui_kit::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    px,
};
use look::{
    ButtonKind, ControlSize, FieldKind, IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _,
};
use protocol::model::ProjectId;

type Choose = Box<dyn Fn(Option<ProjectId>, &mut Window, &mut App)>;

pub struct ProjectPicker {
    input: Entity<InputState>,
    _events: Subscription,
    projects: Vec<(Option<ProjectId>, String)>,
    selected: Option<ProjectId>,
    matches: Vec<usize>,
    cursor: usize,
    scroll: ScrollHandle,
    choose: Choose,
}

impl ProjectPicker {
    pub fn new(
        projects: impl IntoIterator<Item = (ProjectId, String)>,
        selected: Option<ProjectId>,
        window: &mut Window,
        cx: &mut Context<Self>,
        choose: impl Fn(Option<ProjectId>, &mut Window, &mut App) + 'static,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search projects"));
        let events = cx.subscribe_in(&input, window, |this, input, event, window, cx| match event {
            InputEvent::Change => {
                this.search(&input.read(cx).value());
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.apply(this.cursor, window, cx),
            InputEvent::Focus | InputEvent::Blur => {}
        });
        let projects = std::iter::once((None, "All projects".to_owned()))
            .chain(projects.into_iter().map(|(id, name)| (Some(id), name)))
            .collect();
        let mut picker = Self {
            input,
            _events: events,
            projects,
            selected,
            matches: Vec::new(),
            cursor: 0,
            scroll: ScrollHandle::new(),
            choose: Box::new(choose),
        };
        picker.search("");
        picker
    }

    fn search(&mut self, text: &str) {
        let query = text.trim().to_lowercase();
        self.matches = self
            .projects
            .iter()
            .enumerate()
            .filter(|(_, (id, name))| query.is_empty() || (id.is_some() && name.to_lowercase().contains(&query)))
            .map(|(i, _)| i)
            .collect();
        self.cursor = if query.is_empty() {
            self.projects.iter().position(|(id, _)| *id == self.selected).unwrap_or(0)
        } else {
            0
        };
        self.scroll.scroll_to_item(self.cursor);
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        self.cursor = self.cursor.saturating_add_signed(delta).min(self.matches.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.cursor);
        cx.stop_propagation();
        cx.notify();
    }

    fn apply(&self, row: usize, window: &mut Window, cx: &mut App) {
        if let Some(&index) = self.matches.get(row) {
            (self.choose)(self.projects[index].0.clone(), window, cx);
        }
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_query("", window, cx);
        self.input.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn set_query(&mut self, text: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
        self.search(text);
        cx.notify();
    }
}

impl Focusable for ProjectPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for ProjectPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = look::field("find-project", &self.input, FieldKind::Bare, ControlSize::Large)
            .icon(IconName::Search)
            .accessibility_label("Search projects");
        let field = if self.input.read(cx).value().is_empty() {
            field
        } else {
            field.after(
                look::icon_button("clear-query", ButtonKind::Quiet, ControlSize::Small, Glyph::Close)
                    .tooltip("Clear search")
                    .accessibility_label("Clear search")
                    .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx))),
            )
        };
        let mut results = v_flex().w_full().line_over(cx).p(look::ROWS_INSET);
        if self.matches.is_empty() {
            results = results.child(
                div()
                    .p(Space::Medium)
                    .typeset(Type::Body, window)
                    .text_color(look::colors(cx).text_muted)
                    .child("No matching projects"),
            );
        } else {
            let rows = self.matches.iter().enumerate().map(|(row, &index)| {
                let (id, name) = &self.projects[index];
                let selected = self.selected == *id;
                look::list_row(("project-filter-row", index), RowSize::Regular)
                    .button(name.clone())
                    .highlighted(row == self.cursor && !selected)
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .children(selected.then(|| Icon::new(Glyph::Check).sized(IconSize::Regular, window)))
                    .on_click(cx.listener(move |this, _, window, cx| this.apply(row, window, cx)))
            });
            results = results.child(
                v_flex()
                    .id("project-results")
                    .max_h(RowSize::Regular.height(window) * 8.0)
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .children(rows),
            );
        }
        look::over(cx)
            .w(px(226.0))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.step(1, cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.step(-1, cx)))
            .child(v_flex().w_full().child(div().p(look::ROWS_INSET).child(field)).child(results))
    }
}
