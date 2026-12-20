use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{NamedColor, Type, Typeset as _};

const COLUMNS: usize = 3;
const COLUMN: f32 = 300.0;
const ROW: f32 = 28.0;
const SWATCH: f32 = 20.0;

type Group = (&'static str, Vec<NamedColor>);

fn groups(roles: &[NamedColor]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for role in roles {
        match groups.last_mut() {
            Some((group, members)) if *group == role.group => members.push(*role),
            _ => groups.push((role.group, vec![*role])),
        }
    }
    groups
}

/// The groups in order, in columns about as tall as each other.
fn columns(groups: Vec<Group>) -> Vec<Vec<Group>> {
    let rows = |group: &Group| group.1.len() + 1;
    let total: usize = groups.iter().map(rows).sum();
    let mut columns: Vec<Vec<_>> = vec![Vec::new()];
    let mut filled = 0;
    for group in groups {
        let full = filled * COLUMNS >= total * columns.len();
        if full && columns.len() < COLUMNS {
            columns.push(Vec::new());
        }
        filled += rows(&group);
        if let Some(column) = columns.last_mut() {
            column.push(group);
        }
    }
    columns
}

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let (edge, muted, faint) = (colors.edge, colors.text_muted, colors.text_faint);
    let swatch = |role: &NamedColor| {
        let chip = div().flex_none().size(px(SWATCH)).rounded(px(4.0)).border_1().border_color(edge).bg(role.color);
        let name = div().w(px(150.0)).typeset(Type::Detail, window).child(role.name);
        let value = div().typeset(Type::Detail, window).text_color(faint).child(role.hex());
        h_flex().h(px(ROW)).gap_2().child(chip).child(name).child(value)
    };
    let group = |(title, members): &Group| {
        let title =
            div().h(px(ROW)).flex().items_end().pb_1().typeset(Type::Body, window).text_color(muted).child(*title);
        v_flex().child(title).children(members.iter().map(swatch))
    };
    let columns = columns(groups(&colors.roles()));
    let columns = columns.iter().map(|column| v_flex().w(px(COLUMN)).flex_none().children(column.iter().map(group)));
    h_flex().items_start().text_color(colors.text).children(columns)
}
