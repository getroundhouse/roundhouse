use gpui_kit::{IntoElement as _, Styled as _, px};
use look::on_boards::Undecided;
use look::{RowSize, Type, Typeset as _};

use super::connections::ProviderSet;
use crate::collections::{self, Machine};

impl ProviderSet {
    fn rows(self) -> Vec<Machine> {
        self.entries()
            .into_iter()
            .filter(|p| p.kind.is_some())
            .enumerate()
            .map(|(i, connection)| {
                let (size, image) = match i {
                    0 | 1 => ("8 CPUs  ·  16 GiB", "Not built"),
                    2 => ("Provider default", "Build failed"),
                    3 => ("4 CPUs  ·  8 GiB", "Building"),
                    _ => ("Provider default", "Not built"),
                };
                let details = connection
                    .kind
                    .into_iter()
                    .filter(|k| !k.eq_ignore_ascii_case(&connection.name))
                    .chain(connection.fields.into_iter().map(|(_, v)| v))
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                Machine { name: connection.name, details, size: size.into(), image }
            })
            .collect()
    }
}

pub fn machine_table(set: ProviderSet, width: u16, hover: Option<usize>) -> Undecided {
    Undecided::new(move |window, cx| {
        let width = px(f32::from(width));
        let rows = set
            .rows()
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                let row = look::list_row(format!("machine-{i}"), RowSize::Large)
                    .highlighted(hover == Some(i))
                    .on_click(|_, _, _| {});
                (m, row)
            })
            .collect();
        collections::machine_table(rows, width, window, cx)
            .w(width)
            .bg(look::colors(cx).pane)
            .text_color(look::colors(cx).text)
            .typeset(Type::Body, window)
            .into_any_element()
    })
}
