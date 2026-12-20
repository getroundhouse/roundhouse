use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::{App, Div, ParentElement as _, Styled as _, Window, div, px};
use look::{IconSize, IconSizing as _, Lined as _, RowSize, Space, Type, Typeset as _};
use protocol::model::limits::Limit;
use protocol::model::{Account, AgentKind};

use super::accounts::List;
use super::{AgentPage, Agents, Login, MachineLogin, navigation, words};

fn note(text: impl Into<String>, window: &Window, cx: &App) -> Div {
    div().typeset(Type::Detail, window).text_color(look::colors(cx).text_muted).child(text.into())
}

fn seen(login: &MachineLogin, now: i64, cx: &App) -> String {
    look::day_ago(login.last_seen_ms, now, cx).map_or_else(String::new, |when| format!("Seen {when}"))
}

impl Agents<'_> {
    pub(super) fn rail(&self, list: &List<'_>, selected: Option<&Login>, window: &Window, cx: &App) -> Div {
        let mut rows = v_flex().flex_none().gap(Space::XSmall);
        if !list.hub.is_empty() {
            let label =
                if list.hub.len() > 5 { format!("Hub logins  ·  {}", list.hub.len()) } else { "Hub logins".into() };
            rows = rows.child(note(label, window, cx).px(Space::Medium));
        }
        for &account in &list.hub {
            let called = crate::names::called(self.records, account);
            let status = self.status(account, cx);
            let sub = match &status.state {
                words::Standing::Held(_) | words::Standing::EndingSoon(_) => (self.limits.of(&account.id))
                    .week(self.now_ms)
                    .and_then(Limit::left_percent)
                    .map_or_else(|| status.title.clone(), |left| format!("{left}% left this week")),
                words::Standing::Ended(when) => when.clone(),
                words::Standing::Disconnected => status.title.clone(),
            };
            let cells = h_flex()
                .gap(Space::Small)
                .flex_1()
                .min_w_0()
                .child(navigation::caption(&called, &sub, window, cx))
                .children(status.warning(window, cx));
            let key = Login::Hub(account.id.clone());
            let row = look::list_row(format!("account-{}", account.id), RowSize::Large)
                .listed(format!("{called}, {sub}, {}", status.title))
                .chosen(selected == Some(&key))
                .wraps()
                .on_click(self.open(AgentPage::Login(key)))
                .child(cells);
            rows = rows.child(row);
        }
        if !list.machines.is_empty() {
            let mut heading = div().child(note("Machine logins", window, cx).px(Space::Medium));
            if !list.hub.is_empty() {
                heading = heading.mt(Space::Medium).pt(Space::Large).line_over(cx);
            }
            rows = rows.child(heading);
            for m in &list.machines {
                rows = rows.child(self.machine_row(m, true, selected, window, cx));
            }
        }
        rows
    }

    fn machine_row(
        &self,
        m: &MachineLogin,
        beside: bool,
        selected: Option<&Login>,
        window: &Window,
        cx: &App,
    ) -> look::ListRow {
        let summary = format!("{}  ·  {}", m.machine, seen(m, self.now_ms, cx));
        let cells = h_flex()
            .flex_1()
            .min_w_0()
            .gap(Space::Medium)
            .child(navigation::caption(m.identity(), &summary, window, cx))
            .children((!beside).then(|| navigation::arrow(window, cx)));
        look::list_row(format!("machine-{}-{}", m.provider, m.instance), RowSize::Large)
            .listed(format!("{}, {summary}", m.identity()))
            .chosen(selected == Some(&m.key()))
            .wraps()
            .on_click(self.open(AgentPage::Login(m.key())))
            .child(cells)
    }

    pub(super) fn machine_list(&self, list: &List<'_>, window: &Window, cx: &App) -> Div {
        let lead = format!("{} uses the login on each machine. Sign in or out on that machine.", list.agent.name);
        let head = v_flex()
            .gap(Space::Small)
            .child(div().typeset(Type::Heading, window).child("Machine logins"))
            .child(div().text_color(look::colors(cx).text_muted).child(lead));
        let mut rows = v_flex().line_over(cx);
        if list.machines.is_empty() {
            rows = rows.child(look::nothing_to_show("No machine logins reported"));
        }
        for m in &list.machines {
            let when = look::day_ago(m.last_seen_ms, self.now_ms, cx)
                .map_or_else(String::new, |day| format!("Last seen {day}"));
            rows = rows.child(
                h_flex()
                    .py(Space::Large)
                    .gap(Space::Medium)
                    .line_under(cx)
                    .child(
                        Icon::new(IconName::HardDrive)
                            .sized(IconSize::Large, window)
                            .text_color(look::colors(cx).text_muted),
                    )
                    .child(navigation::caption(&m.machine, m.identity(), window, cx))
                    .child(note(when, window, cx)),
            );
        }
        v_flex().gap(Space::XLarge).child(head).child(rows)
    }

    pub(super) fn table(&self, list: &List<'_>, window: &Window, cx: &App) -> Div {
        let small = list.width < px(554.0);
        let mut groups = v_flex().gap(Space::XLarge);
        if !list.hub.is_empty() {
            let mut head = h_flex()
                .gap(Space::Medium)
                .line_under(cx)
                .px(Space::Medium)
                .pb(Space::Medium)
                .child(note("Hub logins", window, cx).flex_1());
            if !small {
                head = head.child(note("Status", window, cx).w(px(158.0)));
            }
            if self.agent == AgentKind::Claude {
                for label in ["5h left", "7d left"] {
                    head = head.child(note(label, window, cx).w(px(104.0)));
                }
            }
            let mut rows = v_flex().child(head.child(div().w(px(16.0))));
            for account in &list.hub {
                let row = self.table_row(list, account, small, window, cx);
                rows =
                    rows.child(div().relative().child(row).child(div().absolute().bottom_0().w_full().line_under(cx)));
            }
            groups = groups.child(rows);
        }
        if !list.machines.is_empty() {
            let mut rows = v_flex().gap(Space::Small).child(note("Machine logins", window, cx).px(Space::Medium));
            for m in &list.machines {
                rows = rows.child(div().line_under(cx).child(self.machine_row(m, false, None, window, cx)));
            }
            groups = groups.child(rows);
        }
        groups
    }

    fn table_row(&self, list: &List<'_>, account: &Account, small: bool, window: &Window, cx: &App) -> look::ListRow {
        let called = crate::names::called(self.records, account);
        let status = self.status(account, cx);
        let label = h_flex()
            .gap(Space::Small)
            .child(div().emphasis().min_w_0().truncate().child(called.clone()))
            .children(list.is_default(account).then(super::super::super::lists::default_badge));
        let mut title = v_flex().gap(Space::XSmall).min_w_0().flex_1().child(label);
        if small {
            title = title.child(status.list_label(window, cx).typeset(Type::Detail, window));
        } else {
            let how = if self.agent == AgentKind::Codex {
                Some("ChatGPT plan".to_owned())
            } else {
                words::last_used(account, self.now_ms, cx)
            };
            title = title.children(how.map(|t| note(t, window, cx).truncate()));
        }
        let mut cells = h_flex().gap(Space::Medium).flex_1().min_w_0().child(title);
        if !small {
            let date = account
                .held_login
                .and_then(|h| h.ends_at_ms)
                .filter(|_| matches!(status.state, words::Standing::Ended(_) | words::Standing::EndingSoon(_)))
                .and_then(|ms| look::date(ms, cx));
            cells = cells.child(
                v_flex()
                    .w(px(158.0))
                    .gap(Space::XSmall)
                    .child(status.list_label(window, cx))
                    .children(date.map(|date| note(date, window, cx).pl(Space::XLarge))),
            );
        }
        if self.agent == AgentKind::Claude {
            cells = cells.children(self.short_limits(account, cx));
        }
        look::list_row(format!("account-{}", account.id), RowSize::Large)
            .link(format!("{called}, {}", status.title))
            .wraps()
            .on_click(self.open(AgentPage::Login(Login::Hub(account.id.clone()))))
            .child(cells.child(navigation::arrow(window, cx)))
    }
}
