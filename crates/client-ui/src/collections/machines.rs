use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{EDGE, IconSize, IconSizing as _, ListRow, RowSize, Space, Type, Typeset as _};

use super::cells::{measure, title};

pub struct Machine {
    pub name: String,
    pub details: String,
    pub size: String,
    pub image: &'static str,
}

const IMAGE: Pixels = px(110.0);
const SIZE: Pixels = px(139.0);
struct Table<'a> {
    narrow: bool,
    column: Option<Pixels>,
    window: &'a Window,
    cx: &'a App,
}

pub fn machine_table(rows: Vec<(Machine, ListRow)>, width: Pixels, window: &Window, cx: &App) -> Div {
    let available = ((width - SIZE - IMAGE - IconSize::Regular.size(window)) / 2.0).floor();
    let name_width = width
        - available
        - SIZE
        - IMAGE
        - IconSize::Regular.size(window)
        - IconSize::Large.size(window)
        - Space::Medium.size() * 7.0;
    let fits = width >= px(720.0)
        && rows.iter().all(|(m, _)| {
            measure(&m.details, Type::Body, window, cx) <= available
                && measure(&m.name, Type::Body, window, cx) <= name_width
        });
    let table = Table { narrow: width < px(570.0), column: fits.then_some(available), window, cx };
    let mut list = v_flex().child(table.headings()).child(div().h(EDGE).bg(look::colors(cx).edge));
    for (m, row) in rows {
        let label = [&m.name, &m.details, &m.size, m.image]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        list = list.child(row.table_row().link(m.name.clone()).tooltip(label).child(table.row(&m)));
    }
    list
}

impl Table<'_> {
    fn detail(&self, value: impl Into<String>) -> Div {
        div().typeset(Type::Detail, self.window).text_color(look::colors(self.cx).text_muted).child(value.into())
    }

    fn headings(&self) -> Div {
        h_flex()
            .px(Space::Medium)
            .pb(Space::Medium)
            .gap(Space::Medium)
            .child(self.detail("Provider").flex_1())
            .children(self.column.map(|width| self.detail("Connection").w(width)))
            .children((!self.narrow).then(|| self.detail("Workspace size").w(SIZE)))
            .child(self.detail("Base image").w(IMAGE))
            .child(div().w(IconSize::Regular.size(self.window)))
    }

    fn row(&self, machine: &Machine) -> Div {
        let (window, cx) = (self.window, self.cx);
        let muted = look::colors(cx).text_muted;
        let details = &machine.details;
        let mut label = v_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::XSmall)
            .child(title(&machine.name, machine.name.chars().count() > 20).flex_none().emphasis());
        if self.column.is_none() {
            label = label.child(
                self.detail(if details.is_empty() { "—".into() } else { details.clone() })
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis_start(),
            );
        }
        if self.narrow {
            label = label.child(self.detail(machine.size.clone()).truncate());
        }
        let mut contents = h_flex()
            .w_full()
            .flex_none()
            .gap(Space::Medium)
            .px(Space::Medium)
            .child(Icon::new(IconName::Server).sized(IconSize::Large, window).text_color(muted))
            .child(label);
        if let Some(width) = self.column {
            contents = contents
                .h(RowSize::Large.height(window) - EDGE)
                .child(div().w(width).flex_none().truncate().text_color(muted).child(details.clone()));
        } else {
            contents = contents.pt(Space::Medium).pb(Space::Medium.size() - EDGE);
        }
        if !self.narrow {
            contents = contents.child(div().w(SIZE).flex_none().text_color(muted).child(machine.size.clone()));
        }
        contents.child(self.image(machine.image)).child(
            Icon::new(IconName::ChevronRight).sized(IconSize::Regular, window).text_color(look::colors(cx).text_faint),
        )
    }

    fn image(&self, state: &'static str) -> Div {
        let colors = look::colors(self.cx);
        let mut status = h_flex().w(IMAGE).flex_none().gap(Space::Small);
        if state == "Build failed" {
            status = status.child(
                Icon::new(IconName::TriangleAlert).sized(IconSize::Regular, self.window).text_color(colors.warning),
            );
        } else {
            status = status.text_color(colors.text_muted);
        }
        status.child(state)
    }
}
