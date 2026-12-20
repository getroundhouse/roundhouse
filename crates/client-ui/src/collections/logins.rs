use std::fmt::Write as _;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px, relative};
use look::{ListRow, Space, Strength, Type, Typeset as _};

use super::cells::{content, detail, title, warning};

pub fn hub_logins(count: usize, window: &Window, cx: &App) -> Div {
    let mut rows = v_flex().flex_none().gap(Space::XSmall);
    if count > 0 {
        let heading = if count > 5 { format!("Hub logins  ·  {count}") } else { "Hub logins".into() };
        rows = rows.child(detail(&heading, window, cx).px(Space::Medium));
    }
    rows
}

#[derive(Clone, Copy)]
pub enum Login<'a> {
    Connected(Option<u8>),
    Ending(Option<u8>, &'a str),
    Expired,
    Disconnected,
}

impl Login<'_> {
    pub fn row(self, row: ListRow, name: &str, note: Option<&str>, window: &Window, cx: &App) -> ListRow {
        let (weekly, state) = match self {
            Self::Connected(left) => (left, "Connected"),
            Self::Ending(left, when) => (left, when),
            Self::Expired => (None, "Expired"),
            Self::Disconnected => (None, "Disconnected"),
        };
        let mut label = format!("{name}, {state}");
        let mut heading = title(name, true);
        let mut line = content();
        if let Some(left) = weekly {
            let _ = write!(label, ", {left}% left this week");
            if matches!(self, Self::Ending(..)) {
                heading = heading.child(warning(false, window, cx));
            }
            line = line.child(heading).child(meter(left, window, cx));
        } else {
            line = line.child(heading);
            if !matches!(self, Self::Connected(_)) {
                let mut note = h_flex().flex_none().gap(Space::XSmall);
                if !matches!(self, Self::Disconnected) {
                    note = note.child(warning(matches!(self, Self::Expired), window, cx));
                }
                line = line.child(note.child(detail(state, window, cx)));
            }
        }
        if let Some(note) = note {
            let _ = write!(label, ", {note}");
        }
        row.listed(label.clone()).tooltip(label).child(line)
    }
}

fn meter(left: u8, window: &Window, cx: &App) -> Div {
    let colors = look::colors(cx);
    let fill = div().h_full().rounded_full().bg(colors.text).w(relative(f32::from(left) / 100.0));
    let track = div().w(px(44.0)).h(Space::XSmall).rounded_full().bg(Strength::Soft.of(colors.text)).child(fill);
    let amount = div().w(px(34.0)).text_right().child(format!("{left}%"));
    h_flex()
        .flex_none()
        .gap(Space::XSmall)
        .typeset(Type::Detail, window)
        .text_color(colors.text_muted)
        .child(track)
        .child(amount)
}
