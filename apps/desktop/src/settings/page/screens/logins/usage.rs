use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{Space, Type, Typeset as _};
use protocol::model::{Account, LimitWindow};

use super::Agents;
use crate::limits;

impl Agents<'_> {
    pub(super) fn short_limits(&self, account: &Account, cx: &App) -> [Div; 2] {
        let limits = limits::shown_by_window(self.records.account_limits(account).0, self.now_ms);
        [LimitWindow::FiveHours, LimitWindow::SevenDays].map(|period| {
            let cell = h_flex().w(px(104.0)).gap(Space::Small);
            let Some((_, limit)) = limits.iter().find(|(_, l)| l.window == period) else {
                return cell.text_color(look::colors(cx).text_faint).child("—");
            };
            let left = limit.left_percent();
            let bar = limits::bar(left, limits::reserve_for(account, limit), px(4.0), cx);
            cell.child(div().w(px(44.0)).child(bar)).child(format!("{left}%"))
        })
    }

    pub(super) fn usage(&self, a: &Account, short: bool, window: &Window, cx: &App) -> Option<Div> {
        let c = look::colors(cx);
        let limits = limits::shown_by_window(self.records.account_limits(a).0, self.now_ms);
        if limits.is_empty() {
            return a
                .held_login
                .is_some()
                .then(|| div().text_color(c.text_muted).child("Usage appears after the agent reports its limits."));
        }
        let mut usage = v_flex().gap(Space::Medium);
        for (period, limit) in limits {
            let label = match limit.window {
                LimitWindow::FiveHours => "5-hour limit",
                LimitWindow::SevenDays => "Weekly limit",
                LimitWindow::ModelSevenDays | LimitWindow::Unknown => period.as_str(),
            };
            let left = limit.left_percent();
            let resets = limit.resets_at_ms.and_then(|at| look::day_and_time(at, cx)).map(|when| {
                div().typeset(Type::Detail, window).text_color(c.text_muted).child(format!("Resets {when}"))
            });
            let bar = limits::bar(left, limits::reserve_for(a, &limit), px(4.0), cx);
            let ink = if limits::in_reserve(a, &limit) { c.warning } else { c.text };
            let line = h_flex()
                .gap(Space::Medium)
                .child(div().w(px(82.0)).min_w_0().truncate().child(label.to_owned()))
                .child(div().w(px(if short { 62.0 } else { 96.0 })).child(bar))
                .child(div().w(px(72.0)).text_color(ink).child(format!("{left}% left")))
                .children(resets);
            usage = usage.child(line);
        }
        Some(usage)
    }
}
