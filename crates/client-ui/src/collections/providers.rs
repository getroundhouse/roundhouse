use std::fmt::Write as _;

use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Pixels, Styled as _, Window, div, px};
use look::{Lined as _, ListRow, Space, Type, Typeset as _};

use super::cells::{content, detail, glyph, measure, title, warning};

pub struct Connection {
    pub id: String,
    pub name: String,
    /// Local stands alone, outside the type groups.
    pub kind: Option<String>,
    pub fields: Vec<(String, String)>,
    pub status: &'static str,
}

/// Keep the caller's name order within each type. The scroll target counts headings too.
pub fn connections(
    mut entries: Vec<(Connection, ListRow)>,
    width: Pixels,
    reveal: Option<&str>,
    window: &Window,
    cx: &App,
) -> (Div, Option<usize>) {
    entries.sort_by_cached_key(|(p, _)| p.kind.as_ref().map(|k| k.to_lowercase()));
    let ids = entries.iter().map(|(p, _)| p.short_id(entries.iter().map(|(other, _)| other))).collect::<Vec<_>>();
    for ((p, _), id) in entries.iter_mut().zip(ids) {
        if let Some(id) = id {
            let key = if p.fields.iter().any(|(k, _)| k == "ID") { "Connection ID" } else { "ID" };
            p.fields.push((key.into(), id));
        }
    }
    let mut rows = Vec::new();
    let mut target = None;
    let mut columns = Vec::new();
    let mut entries = entries.into_iter();
    let mut group = None;
    while let Some((p, row)) = entries.next() {
        if let Some(kind) = &p.kind
            && group.as_ref() != Some(kind)
        {
            let mut heading = h_flex()
                .gap(Space::Small)
                .mx(Space::Medium)
                .child(glyph(IconName::Server, window, cx))
                .child(div().min_w_0().truncate().emphasis().child(kind.clone()));
            if group.is_some() {
                heading = heading.mt(Space::Large);
            }
            rows.push(heading.into_any_element());
            group.clone_from(&p.kind);
            let rest = entries.as_slice().iter().map(|(q, _)| q).take_while(|q| q.kind == group);
            columns = table_fields(std::iter::once(&p).chain(rest), width, window, cx);
            let headings = cells(detail("Name", window, cx).flex_1(), &columns, |key| detail(key, window, cx));
            rows.push(headings.mx(Space::Medium).mt(Space::Small).into_any_element());
        }
        if reveal == Some(&p.id) {
            target = Some(rows.len());
        }
        rows.push(p.row(row, &columns, window, cx).into_any_element());
        if p.kind.is_none() && !entries.as_slice().is_empty() {
            rows.push(div().mx(Space::Medium).my(Space::Small).line_under(cx).into_any_element());
        }
    }
    (v_flex().gap(Space::XSmall).children(rows), target)
}

struct Column {
    key: String,
    width: Pixels,
}

fn table_fields<'a>(
    group: impl Iterator<Item = &'a Connection>,
    width: Pixels,
    window: &Window,
    cx: &App,
) -> Vec<Column> {
    let mut columns = Vec::<Column>::new();
    for p in group {
        for (key, value) in &p.fields {
            let needed = measure(value, Type::Body, window, cx);
            if let Some(col) = columns.iter_mut().find(|c| c.key == *key) {
                col.width = col.width.max(needed);
            } else {
                columns.push(Column { key: key.clone(), width: measure(key, Type::Detail, window, cx).max(needed) });
            }
        }
    }
    // Budget for the name first. Let a long field use space left over by short ones.
    let mut remaining = f32::from(u16::try_from(columns.len()).unwrap_or(u16::MAX));
    let mut space = width - Space::Medium.size() * (2.0 + remaining) - px(68.0);
    let mut order = (0..columns.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| columns[i].width);
    for index in order {
        let share = space / remaining;
        remaining -= 1.0;
        let col = &mut columns[index];
        col.width = col.width.min(share.max(px(0.0)));
        space -= col.width;
    }
    columns
}

fn cells(title: Div, columns: &[Column], cell: impl Fn(&str) -> Div) -> Div {
    let mut line = h_flex().min_w_0().gap(Space::Medium).child(title);
    for column in columns {
        line = line.child(
            cell(&column.key).w(column.width).flex_none().overflow_hidden().whitespace_nowrap().text_ellipsis_start(),
        );
    }
    line
}

impl Connection {
    // Only show an ID when the name and all public details match another connection.
    fn short_id<'a>(&self, others: impl Iterator<Item = &'a Self>) -> Option<String> {
        let shared = others
            .filter(|p| p.id != self.id && p.kind == self.kind && p.name == self.name && p.fields == self.fields)
            .map(|p| self.id.chars().rev().zip(p.id.chars().rev()).take_while(|(a, b)| a == b).count())
            .max()?;
        let n = (shared + 1).max(4);
        Some(match self.id.char_indices().rev().nth(n - 1) {
            Some((i, _)) if i > 0 => format!("…{}", &self.id[i..]),
            _ => self.id.clone(),
        })
    }

    fn row(&self, row: ListRow, columns: &[Column], window: &Window, cx: &App) -> ListRow {
        let mut label = self.name.clone();
        if let Some(kind) = &self.kind {
            let _ = write!(label, ", {kind}");
        }
        for (k, v) in &self.fields {
            let _ = write!(label, ", {k} {v}");
        }
        let _ = write!(label, ", {}", self.status);
        let row = row.listed(label.clone()).tooltip(label);
        let mut name = title(&self.name, self.name.chars().count() > 20);
        if matches!(self.status, "Disconnected" | "Failed") {
            name = name.child(warning(false, window, cx));
        }
        if self.kind.is_none() {
            return row.child(content().child(name).child(detail("On this hub", window, cx)));
        }
        let line = cells(name, columns, |key| {
            let value = self.fields.iter().find(|f| f.0 == key).map_or("—", |f| f.1.as_str());
            div().typeset(Type::Body, window).text_color(look::colors(cx).text_muted).child(value.to_owned())
        });
        row.child(content().child(line.flex_1()))
    }
}

#[cfg(test)]
mod tests {
    use super::Connection;

    #[test]
    fn an_id_only_distinguishes_connections_with_the_same_name_type_and_details() {
        let provider = |id: &str, host: &str| Connection {
            id: id.into(),
            name: "Build".into(),
            kind: Some("Microsandbox".into()),
            fields: vec![("Host".into(), host.into())],
            status: "Connected",
        };
        let first = provider("remote-a23bc", "Studio");
        let other = provider("remote-b23bc", "Lab");
        assert_eq!(first.short_id([&first, &other].into_iter()), None);
        let same = provider("remote-c23bc", "Studio");
        assert_eq!(first.short_id([&first, &other, &same].into_iter()).as_deref(), Some("…a23bc"));
        assert_eq!(same.short_id([&first].into_iter()).as_deref(), Some("…c23bc"));
    }
}
