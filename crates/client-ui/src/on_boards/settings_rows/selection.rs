use gpui_kit::component::v_flex;
use gpui_kit::{App, Div, IntoElement as _, ParentElement as _, Styled as _, Window, px};
use look::on_boards::Undecided;
use look::{RowSize, Space, Type, Typeset as _};

use super::connections::ProviderSet;
use crate::collections::{self, Login};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LoginSet {
    Single,
    Healthy,
    Ending,
    Unreported,
    LongNames,
}

pub fn login_rows(set: LoginSet, active: usize) -> Undecided {
    Undecided::new(move |window, cx| {
        let entries = set.entries();
        let mut rows = collections::hub_logins(entries.len(), window, cx);
        for (i, Account(name, state)) in entries.into_iter().enumerate() {
            let row =
                look::list_row(format!("login-{i}"), RowSize::Regular).chosen(i + 1 == active).on_click(|_, _, _| {});
            rows = rows.child(state.row(row, name, None, window, cx));
        }
        pane(window, cx)
            .child(
                collections::preferences("Claude Code settings", "New chats use Work", window, cx).chosen(active == 0),
            )
            .child(rows)
            .into_any_element()
    })
}

pub fn provider_rows(set: ProviderSet, active: usize, width: u16) -> Undecided {
    Undecided::new(move |window, cx| {
        let width = px(f32::from(width));
        let entries = set
            .entries()
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let row = look::list_row(format!("provider-{i}"), RowSize::Regular)
                    .chosen(i + 1 == active)
                    .on_click(|_, _, _| {});
                (p, row)
            })
            .collect();
        let (rows, _) = collections::connections(entries, width, None, window, cx);
        pane(window, cx)
            .w(width)
            .child(collections::preferences("Provider settings", "Default · Local", window, cx).chosen(active == 0))
            .child(rows)
            .into_any_element()
    })
}

fn pane(window: &Window, cx: &App) -> Div {
    v_flex()
        .w(px(235.0))
        .bg(look::colors(cx).pane)
        .typeset(Type::Body, window)
        .text_color(look::colors(cx).text)
        .gap(Space::Large)
}

struct Account(&'static str, Login<'static>);

impl LoginSet {
    fn entries(self) -> Vec<Account> {
        let work = Account("Work", Login::Connected(Some(82)));
        let personal = Account("Personal", Login::Connected(Some(37)));
        let side = Account("Side project", Login::Connected(Some(64)));
        let contractor = Account("Contractor", Login::Connected(Some(16)));
        match self {
            Self::Single => vec![work],
            Self::Healthy => vec![work, personal, side, contractor],
            Self::Ending | Self::Unreported => vec![
                work,
                Account("Personal", Login::Ending((self == Self::Ending).then_some(37), "Ends in 9 days")),
                Account("Side project", Login::Expired),
                Account("Contractor", Login::Disconnected),
            ],
            Self::LongNames => vec![
                work,
                contractor,
                Account("International infrastructure", Login::Connected(Some(100))),
                Account("International integrations", Login::Connected(Some(0))),
                personal,
                Account("Research", Login::Connected(None)),
                side,
            ],
        }
    }
}
