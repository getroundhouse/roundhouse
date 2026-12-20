use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Type, Typeset as _};

use super::table::{Columns, here};

/// What's written wide enough for a handheld's sizes on one line.
fn columns(window: &Window) -> Columns {
    Columns { name: 110.0, sample: here(320.0, 340.0, window), written: 220.0, row: here(44.0, 52.0, window) }
}

fn sample(kind: Type) -> &'static str {
    match kind {
        Type::PageTitle => "Notifications",
        Type::Heading => "Start a workspace",
        Type::Body => "Run the tests and fix what fails",
        Type::Detail => "2 minutes ago · 3 files",
        Type::Code => "cargo test --workspace",
        Type::Key => "F",
        Type::KeyHeld => "⌘",
    }
}

pub(super) fn drawn(window: &Window, cx: &App) -> Div {
    let columns = columns(window);
    let row = |&kind: &Type| {
        let [name, font, desk, weight, handheld] = kind.written();
        let size = here(desk, handheld, window);
        let column = div().w(px(columns.sample)).flex_none();
        let set = match kind {
            Type::Code => column.typeset_code(window, cx),
            kind @ (Type::PageTitle | Type::Heading | Type::Body | Type::Detail | Type::Key | Type::KeyHeld) => {
                column.typeset(kind, window)
            }
        };
        columns.row(name, set.child(sample(kind)), format!("{font} · {size} · {weight}"), window, cx)
    };
    columns.of(Type::ALL.iter().map(row), cx)
}
